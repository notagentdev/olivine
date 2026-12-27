//! TaskNotes front matter and pure file-edit plans. No vault writes happen here.
use crate::{
    TaskNote,
    model::{Dependency, Reminder, TimeEntry},
};
use chrono::{DateTime, Datelike, Days, FixedOffset, NaiveDate, Timelike};
use olivin_core::VaultPath;
use saphyr::{LoadableYamlNode, Scalar, Yaml, YamlEmitter};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashSet};

pub type Properties = Map<String, Value>;

#[derive(Clone, Copy, Debug)]
pub enum FieldKind {
    Text,
    Number,
    Boolean,
    Date,
    List,
}
impl FieldKind {
    pub fn parse(self, raw: &str) -> Option<Value> {
        Some(match self {
            Self::Text => json!(raw),
            Self::Number => Value::Number(raw.parse().ok()?),
            Self::Boolean => json!(raw.parse::<bool>().ok()?),
            Self::Date => json!(raw.parse::<NaiveDate>().ok()?.to_string()),
            Self::List => json!(raw.split(',').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>()),
        })
    }
}

/// Form order and visibility are independent of stored task properties.
#[derive(Clone, Debug, Default)]
pub struct Form {
    pub groups: Vec<(String, Vec<String>)>,
    pub hidden: HashSet<String>,
    pub required: HashSet<String>,
}
impl Form {
    pub fn sync_custom(&mut self, keys: &[String]) {
        let mut missing = keys.to_vec();
        for (_, fields) in &self.groups {
            missing.retain(|key| !fields.contains(key));
        }
        if missing.is_empty() {
            return;
        }
        if let Some((_, fields)) = self.groups.iter_mut().find(|(name, _)| name == "custom") {
            fields.extend(missing);
        } else {
            self.groups.push(("custom".into(), missing))
        }
    }
    pub fn missing(&self, task: &TaskNote) -> Vec<&str> {
        let p = encode(task, &FieldMap::default());
        self.required
            .difference(&self.hidden)
            .filter(|name| {
                p.get(*name).is_none_or(|v| {
                    v.is_null()
                        || v.as_str().is_some_and(|s| s.trim().is_empty())
                        || v.as_array().is_some_and(Vec::is_empty)
                })
            })
            .map(String::as_str)
            .collect()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Click {
    #[default]
    Edit,
    Open,
    Ignore,
}
#[derive(Clone, Debug, Default)]
pub struct Preferences {
    pub create: Form,
    pub edit: Form,
    pub click: Click,
    pub double_click: Click,
    pub iso_dates: bool,
    pub twelve_hour: bool,
    pub wrap_cards: bool,
    pub priority_bar: bool,
    pub checklist_count: bool,
    pub attachment_count: bool,
    pub hide_completed_overdue: bool,
    pub debounce_ms: u32,
    pub hidden_elements: HashSet<String>,
    pub last_seen_release: Option<String>,
}
impl Preferences {
    pub fn show_release(&self, version: &str, requested: bool) -> bool {
        requested || self.last_seen_release.as_deref() != Some(version)
    }
    pub fn display(&self, date: &str, compact: bool) -> Option<String> {
        let dt = crate::rrule::datetime(date)?;
        let fmt = if compact {
            "%b %-d"
        } else if self.iso_dates {
            "%F"
        } else {
            "%b %-d, %Y"
        };
        let mut result = dt.format(fmt).to_string();
        if date.contains('T') {
            result.push_str(&dt.format(if self.twelve_hour { " %-I:%M %p" } else { " %H:%M" }).to_string());
        }
        Some(result)
    }
}

/// Overrides keyed by the stock TaskNotes names. Native tags are never remapped.
#[derive(Default, Debug, Clone)]
pub struct FieldMap(pub BTreeMap<String, String>);
impl FieldMap {
    pub fn key<'a>(&'a self, field: &'a str) -> &'a str {
        if field == "tags" { field } else { self.0.get(field).map_or(field, String::as_str) }
    }
}
const SYSTEM: &[&str] = &[
    "id",
    "recurrence_parent",
    "occurrence_date",
    "recurrence_original_date",
    "occurrence_materialization",
    "occurrence_next_trigger",
    "occurrence_template",
    "icsEventId",
    "attachments",
];

fn json_value(node: &Yaml<'_>) -> Option<Value> {
    Some(match node {
        Yaml::Value(Scalar::String(v)) => json!(v),
        Yaml::Value(Scalar::Integer(v)) => json!(v),
        Yaml::Value(Scalar::FloatingPoint(v)) if v.0.is_finite() => json!(v.0),
        Yaml::Value(Scalar::Boolean(v)) => json!(v),
        Yaml::Value(Scalar::Null) => Value::Null,
        Yaml::Sequence(items) => Value::Array(items.iter().map(json_value).collect::<Option<_>>()?),
        Yaml::Mapping(map) => Value::Object(
            map.iter()
                .map(|(key, value)| Some((key.as_str()?.to_owned(), json_value(value)?)))
                .collect::<Option<_>>()?,
        ),
        _ => return None,
    })
}
fn properties(yaml: &str) -> Option<Properties> {
    let mut docs = Yaml::load_from_str(yaml).ok()?.into_iter();
    let Some(doc) = docs.next() else { return Some(Properties::new()) };
    if docs.any(|d| !matches!(d, Yaml::Value(Scalar::Null))) {
        return None;
    }
    match json_value(&doc)? {
        Value::Object(map) => Some(map),
        Value::Null => Some(Properties::new()),
        _ => None,
    }
}
fn string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(_) | Value::Bool(_) => Some(v.to_string()),
        _ => None,
    }
}
fn strings(v: &Value) -> Vec<String> {
    match v {
        Value::Array(a) => a.iter().filter_map(string).collect(),
        _ => string(v).into_iter().collect(),
    }
}
fn objects(v: &Value) -> impl Iterator<Item = &Properties> {
    v.as_array().into_iter().flatten().filter_map(Value::as_object)
}

pub fn read(yaml: &str, map: &FieldMap) -> TaskNote {
    let mut p = properties(yaml).unwrap_or_default();
    let mut take = |key: &str| p.shift_remove(map.key(key)).unwrap_or_default();
    let mut task = TaskNote {
        title: string(&take("title")).unwrap_or_default(),
        status: string(&take("status")).unwrap_or_default(),
        priority: string(&take("priority")).unwrap_or_default(),
        due: string(&take("due")),
        scheduled: string(&take("scheduled")),
        contexts: strings(&take("contexts")),
        projects: strings(&take("projects")),
        tags: strings(&take("tags")),
        time_estimate: string(&take("timeEstimate")).and_then(|s| s.parse().ok()),
        recurrence: string(&take("recurrence")),
        recurrence_anchor: string(&take("recurrence_anchor")),
        complete_instances: strings(&take("complete_instances")),
        skipped_instances: strings(&take("skipped_instances")),
        completed_date: string(&take("completedDate")),
        date_created: string(&take("dateCreated")),
        date_modified: string(&take("dateModified")),
        time_entries: objects(&take("timeEntries"))
            .filter_map(|m| {
                Some(TimeEntry {
                    start: string(m.get("startTime")?)?,
                    end: m.get("endTime").and_then(string),
                    description: m.get("description").and_then(string),
                })
            })
            .collect(),
        reminders: objects(&take("reminders"))
            .filter_map(|m| {
                Some(Reminder {
                    id: string(m.get("id")?)?,
                    kind: string(m.get("type")?)?,
                    related_to: m.get("relatedTo").and_then(string),
                    offset: m.get("offset").and_then(string),
                    absolute_time: m.get("absoluteTime").and_then(string),
                    description: m.get("description").and_then(string),
                })
            })
            .collect(),
        blocked_by: objects(&take("blockedBy"))
            .filter_map(|m| {
                Some(Dependency {
                    uid: string(m.get("uid")?)?,
                    reltype: m.get("reltype").and_then(string).unwrap_or_else(|| "FINISHTOSTART".into()),
                    gap: m.get("gap").and_then(string),
                })
            })
            .collect(),
        archived: take("archived").as_bool().unwrap_or_default(),
        ..Default::default()
    };
    for (key, value) in p {
        let canonical = SYSTEM.iter().find(|k| map.key(k) == key).copied().unwrap_or(&key);
        task.extra.insert(canonical.to_owned(), value);
    }
    task
}
fn compact(mut v: Value) -> Value {
    if let Some(fields) = v.as_object_mut() {
        fields.retain(|_, v| !v.is_null());
    }
    v
}
/// The properties a task note is written with, under the names of `map`.
pub fn encode(t: &TaskNote, map: &FieldMap) -> Properties {
    let mut p = Properties::new();
    let mut put = |k: &str, v: Value| {
        if !(v.is_null() || v.as_array().is_some_and(Vec::is_empty) || v.as_str() == Some("")) {
            p.insert(map.key(k).into(), v);
        }
    };
    put("title", json!(t.title));
    put("status", json!(t.status));
    put("priority", json!(t.priority));
    put("due", json!(t.due));
    put("scheduled", json!(t.scheduled));
    put("contexts", json!(t.contexts));
    put("projects", json!(t.projects));
    put("tags", json!(t.tags));
    put("timeEstimate", json!(t.time_estimate));
    put("recurrence", json!(t.recurrence));
    put("recurrence_anchor", json!(t.recurrence_anchor));
    put("complete_instances", json!(t.complete_instances));
    put("skipped_instances", json!(t.skipped_instances));
    put("completedDate", json!(t.completed_date));
    put("dateCreated", json!(t.date_created));
    put("dateModified", json!(t.date_modified));
    put(
        "timeEntries",
        Value::Array(
            t.time_entries
                .iter()
                .map(|e| compact(json!({"startTime":e.start,"endTime":e.end,"description":e.description})))
                .collect(),
        ),
    );
    put("reminders",Value::Array(t.reminders.iter().map(|r|compact(json!({"id":r.id,"type":r.kind,"relatedTo":r.related_to,"offset":r.offset,"absoluteTime":r.absolute_time,"description":r.description}))).collect()));
    put(
        "blockedBy",
        Value::Array(
            t.blocked_by.iter().map(|d| compact(json!({"uid":d.uid,"reltype":d.reltype,"gap":d.gap}))).collect(),
        ),
    );
    if t.archived {
        put("archived", Value::Bool(true));
    }
    for (k, v) in &t.extra {
        p.insert(map.key(k).into(), v.clone());
    }
    p
}
fn emit(p: Properties) -> Option<String> {
    let text = Value::Object(p).to_string();
    let docs = Yaml::load_from_str(&text).ok()?;
    let mut out = String::new();
    YamlEmitter::new(&mut out).dump(docs.first()?).ok()?;
    Some(format!("{}\n", out.strip_prefix("---\n").unwrap_or(&out).trim_end()))
}
/// Update only fields whose projection changed. Refuse to overwrite unsupported YAML.
pub fn write(t: &TaskNote, map: &FieldMap, original: &str) -> String {
    let Some(mut p) = properties(original) else { return original.into() };
    let before = encode(&read(original, map), map);
    let after = encode(t, map);
    if before == after {
        return original.into();
    }
    let mut changes: Vec<(String, Option<Value>)> = Vec::new();
    for k in before.keys().filter(|k| !after.contains_key(*k)) {
        p.shift_remove(k);
        changes.push((k.clone(), None));
    }
    for (k, mut v) in after {
        if before.get(&k) != Some(&v) {
            if k == map.key("status")
                && p.get(&k).is_some_and(Value::is_boolean)
                && let Some(b) = v.as_str().and_then(|s| s.parse::<bool>().ok())
            {
                v = json!(b);
            }
            changes.push((k.clone(), Some(v.clone())));
            p.insert(k, v);
        }
    }
    splice(original, changes, &p).or_else(|| emit(p)).unwrap_or_else(|| original.into())
}

/// Every property of the front matter `yaml`.
pub fn all(yaml: &str) -> Option<Properties> {
    properties(yaml)
}

/// One property of the front matter `yaml`.
pub fn property(yaml: &str, key: &str) -> Option<Value> {
    properties(yaml)?.shift_remove(key)
}

/// The front matter `yaml` with one property set (`Some`) or removed (`None`); every other line stays as it is.
/// `None` when the front matter cannot be read.
pub fn set_property(yaml: &str, key: &str, value: Option<Value>) -> Option<String> {
    let mut wanted = properties(yaml)?;
    if wanted.get(key) == value.as_ref() {
        return Some(yaml.into());
    }
    match &value {
        Some(v) => {
            wanted.insert(key.into(), v.clone());
        }
        None => {
            wanted.shift_remove(key);
        }
    }
    splice(yaml, vec![(key.into(), value)], &wanted)
}

/// `original` with only the lines of the changed keys written anew: the other lines keep their form (`01234`, `1.10`)
/// and their comments. `None` when the result does not read as `wanted`.
fn splice(original: &str, changes: Vec<(String, Option<Value>)>, wanted: &Properties) -> Option<String> {
    // The lines of each key of the top level; `None`: comments and blank lines between two keys.
    let mut blocks: Vec<(Option<String>, String)> = Vec::new();
    for line in original.split_inclusive('\n') {
        let key = top_key(line);
        if key.is_some() || blocks.is_empty() {
            blocks.push((key, line.to_owned()));
        } else if let Some((_, text)) = blocks.last_mut() {
            text.push_str(line);
        }
    }
    let line_end = if original.contains("\r\n") { "\r\n" } else { "\n" };
    for (key, value) in changes {
        let mut written = String::new();
        if let Some(value) = value {
            let mut one = Properties::new();
            one.insert(key.clone(), value);
            written = emit(one)?.replace('\n', line_end);
        }
        match blocks.iter_mut().find(|(known, _)| known.as_ref() == Some(&key)) {
            Some((_, text)) => {
                let kept = after_value(text).to_owned();
                if let Some(comment) = comment_of(text)
                    && written.lines().count() == 1
                {
                    written = format!("{}{comment}{line_end}", written.trim_end());
                }
                *text = written + &kept;
            }
            None => {
                if let Some((_, last)) = blocks.last_mut()
                    && !last.is_empty()
                    && !last.ends_with('\n')
                {
                    last.push_str(line_end);
                }
                blocks.push((Some(key), written));
            }
        }
    }
    let mut text: String = blocks.into_iter().map(|(_, text)| text).collect();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push_str(line_end);
    }
    (properties(&text)? == *wanted).then_some(text)
}

/// The key a line of the top level begins with.
fn top_key(line: &str) -> Option<String> {
    if line.starts_with([' ', '\t', '#', '-', '\r', '\n']) {
        return None;
    }
    let line = line.trim_end();
    let key = line.split_once(": ").map(|(key, _)| key).or_else(|| line.strip_suffix(':'))?.trim_end();
    let bare = ['"', '\''].iter().find_map(|quote| key.strip_prefix(*quote)?.strip_suffix(*quote));
    Some(bare.unwrap_or(key).to_owned())
}

/// The comments and blank lines at the end of the lines of a key: they belong to what comes next.
fn after_value(block: &str) -> &str {
    let mut end = block.len();
    for line in block.split_inclusive('\n').skip(1).collect::<Vec<_>>().into_iter().rev() {
        if !line.trim().is_empty() && !line.starts_with('#') {
            break;
        }
        end -= line.len();
    }
    block.get(end..).unwrap_or_default()
}

/// The comment behind the value of a key of one line, with the space before it.
fn comment_of(block: &str) -> Option<&str> {
    let line = block.strip_suffix(after_value(block))?.trim_end();
    if line.contains('\n') {
        return None;
    }
    let (value, comment) = line.split_at_checked(line.find(" #")?)?;
    // A `#` inside of quotes is no comment.
    (properties(value)? == properties(line)?).then_some(comment)
}

#[derive(Clone, Debug)]
pub enum Identifier {
    Tag(String),
    Property { key: String, value: String },
}
impl Default for Identifier {
    fn default() -> Self {
        Self::Tag("task".into())
    }
}
impl Identifier {
    pub fn matches(&self, yaml: &str) -> Result<bool, String> {
        let p = properties(yaml).ok_or("Invalid front matter")?;
        match self {
            Self::Tag(tag) => Ok(p.get("tags").is_some_and(|v| strings(v).contains(tag))),
            Self::Property { key, value } => {
                if key.trim().is_empty() {
                    return Err("Missing task property name".into());
                }
                Ok(p.get(key)
                    .is_some_and(|v| value.is_empty() || string(v).is_some_and(|s| s.eq_ignore_ascii_case(value))))
            }
        }
    }
    pub fn edit_tags(&self, task: &mut TaskNote, visible: Vec<String>, hide_children: bool) {
        task.tags.retain(|tag|matches!(self,Self::Tag(root) if tag==root || (hide_children && tag.strip_prefix(root).is_some_and(|s|s.starts_with('/')))));
        merge(&mut task.tags, visible);
    }
}
fn merge(target: &mut Vec<String>, items: impl IntoIterator<Item = String>) {
    for item in items {
        if !target.contains(&item) {
            target.push(item)
        }
    }
}

#[derive(Default, Clone, Debug)]
pub struct Choice {
    pub value: String,
    pub label: String,
    pub color: String,
    pub icon: String,
    pub completed: bool,
    pub skip: bool,
    pub next: Option<String>,
    pub archive_minutes: Option<u32>,
}
fn choices(values: &[&str]) -> Vec<Choice> {
    values
        .iter()
        .map(|v| Choice { value: v.to_string(), label: v.to_string(), completed: *v == "done", ..Default::default() })
        .collect()
}
pub fn statuses() -> Vec<Choice> {
    choices(&["none", "open", "in-progress", "done"])
}
pub fn priorities() -> Vec<Choice> {
    choices(&["none", "low", "normal", "high"])
}
pub fn next_status<'a>(all: &'a [Choice], current: &str) -> Option<&'a Choice> {
    let index = all.iter().position(|v| v.value == current)?;
    if let Some(next) = all.get(index)?.next.as_ref() {
        return all.iter().find(|v| v.value == *next);
    }
    all.iter().cycle().skip(index + 1).take(all.len()).find(|v| !v.skip)
}
#[derive(Clone, Copy, Debug, Default)]
pub enum DefaultDay {
    #[default]
    None,
    Today,
    Tomorrow,
    NextWeek,
}
impl DefaultDay {
    fn resolve(self, day: NaiveDate) -> Option<String> {
        day.checked_add_days(Days::new(match self {
            Self::None => return None,
            Self::Today => 0,
            Self::Tomorrow => 1,
            Self::NextWeek => 7,
        }))
        .map(|d| d.to_string())
    }
}
#[derive(Default, Debug, Clone)]
pub struct Defaults {
    pub fields: TaskNote,
    pub scheduled: DefaultDay,
    pub due: DefaultDay,
    pub projects_only_if_empty: bool,
}
impl Defaults {
    pub fn apply(&self, t: &mut TaskNote, today: NaiveDate) {
        let d = &self.fields;
        if t.status.is_empty() {
            t.status.clone_from(&d.status)
        }
        if t.priority.is_empty() {
            t.priority.clone_from(&d.priority)
        }
        if t.scheduled.is_none() {
            t.scheduled = self.scheduled.resolve(today)
        }
        if t.due.is_none() {
            t.due = self.due.resolve(today)
        }
        t.time_estimate = t.time_estimate.or(d.time_estimate.filter(|n| *n > 0));
        t.recurrence = t.recurrence.take().or_else(|| d.recurrence.clone());
        if t.reminders.is_empty() {
            t.reminders.clone_from(&d.reminders)
        }
        merge(&mut t.tags, d.tags.clone());
        merge(&mut t.contexts, d.contexts.clone());
        if t.projects.is_empty() || !self.projects_only_if_empty {
            merge(&mut t.projects, d.projects.clone())
        }
        for (k, v) in &d.extra {
            t.extra.entry(k).or_insert_with(|| v.clone());
        }
    }
}

#[derive(Debug, Default)]
pub struct FileFilter {
    pub tags: Vec<String>,
    pub folders: Vec<VaultPath>,
    pub excluded: Vec<VaultPath>,
    pub property: Option<String>,
    pub values: Vec<String>,
    pub negative: bool,
}
impl FileFilter {
    pub fn matches(&self, path: &VaultPath, tags: &[String], p: &Properties) -> bool {
        let inside =
            |folder: &VaultPath| path.as_str().strip_prefix(folder.as_str()).is_some_and(|s| s.starts_with('/'));
        !self.excluded.iter().any(inside)
            && (self.folders.is_empty() || self.folders.iter().any(inside))
            && (self.tags.is_empty() || self.tags.iter().any(|t| tags.contains(t)))
            && self.property.as_ref().is_none_or(|k| {
                p.get(k).is_some_and(|v| {
                    self.values.is_empty()
                        || strings(v).iter().any(|s| self.values.iter().any(|a| a.eq_ignore_ascii_case(s)))
                            != self.negative
                })
            })
    }
}

/// Caller supplies the instant, the current note and one UUID per creation/preview.
pub struct Template<'a> {
    pub task: &'a TaskNote,
    pub now: DateTime<FixedOffset>,
    pub current: Option<&'a VaultPath>,
    pub filename: &'a str,
    pub details: &'a str,
    pub uuid: uuid::Uuid,
    pub variables: BTreeMap<String, String>,
}
fn base36(mut n: u32) -> String {
    let mut chars = Vec::new();
    loop {
        chars.push(char::from_digit(n % 36, 36).unwrap_or('0'));
        n /= 36;
        if n == 0 {
            break;
        }
    }
    chars.into_iter().rev().collect()
}
fn case(title: &str, style: &str) -> Option<String> {
    let words = title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>();
    Some(match style {
        "" => title.into(),
        "Lower" => title.to_lowercase(),
        "Upper" => title.to_uppercase(),
        "Snake" => words.join("_"),
        "Kebab" => words.join("-"),
        "Camel" | "Pascal" => words
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let mut chars = w.chars();
                if i == 0 && style == "Camel" {
                    w.clone()
                } else {
                    chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
                }
            })
            .collect(),
        _ => return None,
    })
}
fn project_path(s: &str) -> Option<VaultPath> {
    let s = s.trim_start_matches("[[").trim_end_matches("]]");
    let s = s.split_once("](").map_or(s, |(_, v)| v.trim_end_matches(')'));
    let s = s.split(['|', '#']).next()?;
    VaultPath::new(s.strip_suffix(".md").unwrap_or(s))
}
impl Template<'_> {
    fn value(&self, key: &str, folder: bool) -> String {
        if let Some(v) = self.variables.get(key) {
            return v.clone();
        }
        let t = self.task;
        let now = self.now;
        if let Some(style) = key.strip_prefix("title") {
            return case(&t.title, style).unwrap_or_default();
        }
        if let Some(style) = key.strip_prefix("icsEventTitle") {
            return case(self.variables.get("icsEventTitle").map_or("", String::as_str), style).unwrap_or_default();
        }
        if let Some(format) = match key {
            "date" => Some("%F"),
            "year" => Some("%Y"),
            "shortYear" => Some("%y"),
            "month" => Some("%m"),
            "day" => Some("%d"),
            "monthName" => Some("%B"),
            "monthNameShort" => Some("%b"),
            "dayName" => Some("%A"),
            "dayNameShort" => Some("%a"),
            "week" => Some("%V"),
            "shortDate" => Some("%y%m%d"),
            "time" => Some("%H%M%S"),
            "time24" => Some("%H:%M"),
            "time12" => Some("%I:%M %p"),
            "hour" | "hourPadded" => Some("%H"),
            "hour12" => Some("%I"),
            "minute" => Some("%M"),
            "second" => Some("%S"),
            "ampm" => Some("%p"),
            "timestamp" => Some("%F-%H%M%S"),
            "dateTime" => Some("%F-%H%M"),
            "milliseconds" | "ms" => Some("%3f"),
            "timezone" | "utcOffset" => Some("%:z"),
            "timezoneShort" | "utcOffsetShort" => Some("%z"),
            _ => None,
        } {
            return now.format(format).to_string();
        }
        match key {
            "quarter" => now.quarter().to_string(),
            "unix" => now.timestamp().to_string(),
            "unixMs" => now.timestamp_millis().to_string(),
            "utcZ" => "Z".into(),
            "uuid" => self.uuid.to_string(),
            "nano" => format!("{}{:.5}", now.timestamp_millis(), self.uuid.simple().to_string()),
            "zettel" => format!("{}{}", now.format("%y%m%d"), base36(now.num_seconds_from_midnight())),
            "currentNoteTitle" => self.current.map_or("", VaultPath::stem).into(),
            "currentNotePath" => {
                self.current.and_then(VaultPath::parent).map(|p| p.as_str().into()).unwrap_or_default()
            }
            "parentNote" => self.current.map(|p| p.as_str().trim_end_matches(".md").to_owned()).unwrap_or_default(),
            "priority" => t.priority.clone(),
            "status" => t.status.clone(),
            "priorityShort" | "statusShort" => if key == "priorityShort" { &t.priority } else { &t.status }
                .chars()
                .take(1)
                .collect::<String>()
                .to_uppercase(),
            "context" => t.contexts.first().cloned().unwrap_or_default(),
            "contexts" => t.contexts.join(if folder { "/" } else { ", " }),
            "project" | "projects" | "projectFilePath" | "projectFilePaths" | "projectFolder" | "projectFolders" => t
                .projects
                .iter()
                .take(if key.ends_with('s') { usize::MAX } else { 1 })
                .filter_map(|s| project_path(s))
                .filter_map(|p| {
                    if key.starts_with("projectFolder") {
                        p.parent().map(|p| p.as_str().to_owned())
                    } else if key.starts_with("projectFile") {
                        Some(p.as_str().into())
                    } else {
                        Some(p.file_name().into())
                    }
                })
                .collect::<Vec<_>>()
                .join("/"),
            "dueDate" | "due" | "scheduledDate" | "scheduled" => {
                if key.starts_with("due") { &t.due } else { &t.scheduled }
                    .as_deref()
                    .unwrap_or_default()
                    .chars()
                    .take(10)
                    .collect()
            }
            "tags" => t.tags.join(", "),
            "hashtags" => t.tags.iter().map(|s| format!("#{s}")).collect::<Vec<_>>().join(" "),
            "timeEstimate" => t.time_estimate.map(|v| v.to_string()).unwrap_or_default(),
            "filename" => self.filename.into(),
            "details" => self.details.into(),
            "detailsPreview" | "detailsShort" => self.details.chars().take(50).collect(),
            _ => t.extra.get(key).and_then(string).unwrap_or_default(),
        }
    }
    pub fn render(&self, template: &str, folder: bool) -> String {
        let mut rest = template;
        let mut result = String::new();
        while let Some((before, tail)) = rest.split_once("{{") {
            let Some((key, next)) = tail.split_once("}}") else { break };
            result.push_str(before);
            result.push_str(&self.value(key.trim(), folder));
            rest = next;
        }
        result.push_str(rest);
        result
    }
    pub fn destination(&self, folder: &str, name: &str, existing: &HashSet<VaultPath>) -> Option<VaultPath> {
        let mut parts = Vec::new();
        for part in self.render(folder, true).split(['/', '\\']) {
            match part.trim() {
                "" | "." => {}
                ".." => {
                    parts.pop()?;
                }
                s => parts.push(sanitize(s)),
            }
        }
        let stem = sanitize(self.render(name, false).trim_end_matches(".md"));
        if stem.is_empty() {
            return None;
        }
        let folder = VaultPath::new(&parts.join("/"));
        (0..=existing.len())
            .filter_map(|i| {
                let name = if i == 0 { format!("{stem}.md") } else { format!("{stem} {i}.md") };
                folder.as_ref().map_or_else(|| VaultPath::new(&name), |f| f.join(&name))
            })
            .find(|p| !existing.contains(p))
    }
}
/// Filename-backed titles still need a property when the filename is lossy.
pub fn write_named(t: &TaskNote, path: &VaultPath, map: &FieldMap, original: &str) -> String {
    let mut stored = t.clone();
    if path.stem() == t.title {
        stored.title.clear()
    }
    write(&stored, map, original)
}
pub fn link(path: &VaultPath, markdown: bool) -> String {
    if markdown {
        format!("[{}]({})", path.stem(), path.as_str().replace(' ', "%20").replace(')', "%29"))
    } else {
        format!("[[{}]]", path.as_str().trim_end_matches(".md"))
    }
}
pub fn block(t: &mut TaskNote, own: &str, dep: Dependency) -> bool {
    if dep.uid == own || dep.uid.is_empty() || t.blocked_by.iter().any(|d| d.uid == dep.uid) {
        return false;
    }
    t.blocked_by.push(dep);
    true
}
pub fn attach(t: &mut TaskNote, path: &VaultPath, allowed: &[&str]) -> bool {
    if path.as_str().contains(['[', ']', '#', '|'])
        || !path.extension().is_some_and(|ext| allowed.iter().any(|a| a.eq_ignore_ascii_case(ext)))
    {
        return false;
    }
    let Some(entries) = t.extra.entry("attachments").or_insert_with(|| json!([])).as_array_mut() else { return false };
    let item = json!(path.as_str());
    if entries.contains(&item) {
        return false;
    }
    entries.push(item);
    true
}
pub fn complete(t: &mut TaskNote, day: NaiveDate, statuses: &[Choice]) -> bool {
    let Some(status) = statuses.iter().find(|s| s.completed) else { return false };
    if t.recurrence.is_some() {
        return false;
    }
    t.status.clone_from(&status.value);
    t.completed_date = Some(day.to_string());
    true
}
pub fn repeat(t: &mut TaskNote, body: &str, statuses: &[Choice], default: &str, reset: bool) -> Option<String> {
    if t.recurrence.is_some()
        || t.extra.contains_key("recurrence_parent")
        || !statuses.iter().any(|s| s.completed && s.value == t.status)
    {
        return None;
    }
    if let Some(day) = t.completed_date.take() {
        merge(&mut t.complete_instances, [day]);
    }
    t.archived = false;
    t.status = default.into();
    if !reset {
        return Some(body.into());
    }
    let check = regex::Regex::new(r"(?m)^([\t >]*(?:[-+*]|\d+[.)])\s+)\[[xX]\]").ok()?;
    Some(check.replace_all(body, "${1}[ ]").into_owned())
}
#[derive(Clone, Debug)]
pub struct FilePlan {
    pub before: VaultPath,
    pub after: VaultPath,
    pub task: TaskNote,
    pub body: String,
}
pub fn archive(
    path: &VaultPath,
    t: &TaskNote,
    body: &str,
    archived: bool,
    move_to: Option<&VaultPath>,
    archive_tag: Option<&str>,
) -> Option<FilePlan> {
    let mut task = t.clone();
    task.archived = archived;
    if let Some(tag) = archive_tag {
        task.tags.retain(|v| v != tag);
        if archived {
            task.tags.push(tag.into())
        }
    }
    let after = match move_to {
        Some(folder) => folder.join(path.file_name())?,
        None => path.clone(),
    };
    Some(FilePlan { before: path.clone(), after, task, body: body.into() })
}
#[derive(Debug)]
pub struct Conversion {
    pub task: TaskNote,
    pub details: String,
    pub target: Option<String>,
    pub prefix: String,
    pub source: String,
    pub checkbox: bool,
}
pub fn convert(
    text: &str,
    settings: &crate::capture::CaptureSettings,
    today: NaiveDate,
    keep_checkbox: bool,
) -> Option<Conversion> {
    let (line, details) = text.split_once('\n').unwrap_or((text, ""));
    let marker = regex::Regex::new(r"^([\t >]*(?:(?:[-+*]|\d+[.)])[\t ]+)?)(\[.\][\t ]+)?").ok()?;
    let m = marker.captures(line)?;
    let prefix = m.get(if keep_checkbox { 0 } else { 1 })?.as_str().to_owned();
    let source = line.get(m.get(0)?.end()..)?.trim();
    if source.is_empty() {
        return None;
    }
    let alias = regex::Regex::new(r"\[\[([^\]]+)\|note\]\]").ok()?;
    let target = alias.captures(source).and_then(|c| c.get(1)).map(|m| m.as_str().into());
    let mut task = crate::capture::parse(&alias.replace(source, ""), settings, today).task;
    if task.title.is_empty()
        && let Some(s) = target.as_deref().and_then(VaultPath::new)
    {
        task.title = s.file_name().to_owned()
    }
    Some(Conversion {
        task,
        details: details.to_owned(),
        target,
        prefix,
        source: source.into(),
        checkbox: m.get(2).is_some(),
    })
}
pub fn inline(line: &str, link: &str) -> String {
    if line.trim().is_empty() { format!("{line}{link}") } else { format!("{line}\n{link}") }
}
pub fn bulk(
    text: &str,
    settings: &crate::capture::CaptureSettings,
    today: NaiveDate,
    keep: bool,
) -> Vec<(usize, Conversion)> {
    text.lines()
        .enumerate()
        .filter_map(|(i, line)| Some((i, convert(line, settings, today, keep).filter(|c| c.checkbox)?)))
        .collect()
}
/// In-place conversion and alias targets add only missing fields. Existing text is never replaced.
pub fn convert_existing(
    yaml: &str,
    body: &str,
    map: &FieldMap,
    defaults: &TaskNote,
    line: Option<&Conversion>,
) -> Option<(String, String)> {
    let mut p = properties(yaml)?;
    let mut result = body.to_owned();
    for t in line.map(|c| &c.task).into_iter().chain([defaults]) {
        for (k, v) in encode(t, map) {
            if k == "tags" {
                let mut tags = p.get(&k).map(strings).unwrap_or_default();
                merge(&mut tags, strings(&v));
                p.insert(k, json!(tags));
            } else {
                p.entry(k).or_insert(v);
            }
        }
    }
    if let Some(c) = line {
        for text in [&c.source, &c.details].into_iter().filter(|s| !s.is_empty()) {
            if !result.is_empty() {
                result.push('\n')
            }
            result.push_str(text)
        }
    }
    Some((emit(p)?, result))
}
fn sanitize(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars().filter(|c| !c.is_control() && !"\\/:*?\"<>|[]#".contains(*c)) {
        if out.len() + c.len_utf8() > 220 {
            break;
        }
        out.push(c)
    }
    out.trim_matches([' ', '.']).into()
}
