//! Tasks fence bodies. Parsing resolves file defaults, presets and dates for a snapshot of the vault day.
//! Reparse on a day change. The caller supplies already indexed lines and the optional expression evaluator.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet, hash_map::RandomState};
use std::hash::BuildHasher;
use std::sync::LazyLock;

use crate::line::{date_field as named_date, split_time};
use chrono::{Local, NaiveDate, NaiveDateTime, NaiveTime};
use fancy_regex::{Regex, RegexBuilder};
use olivin_core::VaultPath;
use serde_json::{Map, Value};

use crate::{Priority, StatusSet, StatusType, TaskLine, dates::parse_range};

const DATES: [&str; 6] = ["created", "start", "scheduled", "due", "done", "cancelled"];
const ELEMENTS: &[&str] = &[
    "id",
    "depends on",
    "priority",
    "estimate",
    "recurrence rule",
    "on completion",
    "tags",
    "created date",
    "start date",
    "scheduled date",
    "due date",
    "done date",
    "cancelled date",
    "toolbar",
    "edit button",
    "postpone button",
    "backlink",
    "nested backlink",
    "task count",
    "tree",
    "urgency",
    "group count",
];
const STATUSES: [(StatusType, &str); 6] = [
    (StatusType::InProgress, "IN_PROGRESS"),
    (StatusType::Todo, "TODO"),
    (StatusType::OnHold, "ON_HOLD"),
    (StatusType::Done, "DONE"),
    (StatusType::Cancelled, "CANCELLED"),
    (StatusType::NonTask, "NON_TASK"),
];
const PRIORITIES: [(Priority, &str, f64); 6] = [
    (Priority::Highest, "highest", 9.),
    (Priority::High, "high", 6.),
    (Priority::Medium, "medium", 3.9),
    (Priority::Normal, "none", 1.95),
    (Priority::Low, "low", 0.),
    (Priority::Lowest, "lowest", -1.8),
];

#[derive(Clone, Debug)]
pub struct TaskItem {
    pub task: TaskLine,
    pub path: VaultPath,
    pub heading: Option<String>,
    pub line: usize,
    pub parent: Option<usize>,
    pub properties: Map<String, Value>,
    /// Original source for copying results and for expression properties.
    pub markdown: String,
    /// Contiguous deeper, non-task lines, with source indentation.
    pub continuation: Vec<String>,
    /// Non-checkbox list items participate only as descendants in a tree.
    pub list_item: bool,
    /// A TaskLine has only optional valid dates. Preserve malformed fields separately at index time.
    pub invalid_dates: Vec<String>,
}

static TAG: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"(?:^|\s)(#[\p{L}\p{M}\p{N}_/-]+)").ok());

impl TaskItem {
    pub fn new(task: TaskLine, path: VaultPath, line: usize) -> Self {
        Self {
            task,
            path,
            line,
            heading: None,
            parent: None,
            properties: Map::new(),
            markdown: String::new(),
            continuation: Vec::new(),
            list_item: false,
            invalid_dates: Vec::new(),
        }
    }

    fn tag_matches(&self) -> impl Iterator<Item = fancy_regex::Match<'_>> {
        TAG.iter()
            .flat_map(|re| re.captures_iter(&self.task.description))
            .filter_map(|m| m.ok()?.get(1))
            .filter(|tag| tag.as_str().chars().skip(1).any(|c| !c.is_ascii_digit()))
    }

    pub fn tags(&self) -> impl Iterator<Item = &str> {
        self.tag_matches().map(|tag| tag.as_str())
    }

    pub fn description_without_tags(&self) -> String {
        let description = &self.task.description;
        let mut text = String::new();
        let mut start = 0;
        for tag in self.tag_matches() {
            text.push_str(description.get(start..tag.start()).unwrap_or_default());
            start = tag.end();
        }
        text.push_str(description.get(start..).unwrap_or_default());
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    pub fn backlink(&self) -> String {
        match &self.heading {
            Some(h) if !h.is_empty() => format!("{} > {h}", self.path.stem()),
            _ => self.path.stem().into(),
        }
    }

    fn date(&self, field: &str) -> Option<NaiveDateTime> {
        if field == "happens" {
            return ["start", "scheduled", "due"].into_iter().filter_map(|f| self.date(f)).min();
        }
        let field = named_date(field)?;
        Some(field.get(&self.task)?.and_time(self.task.times.get(&field).copied().unwrap_or_default()))
    }

    fn invalid(&self, field: &str) -> bool {
        self.invalid_dates
            .iter()
            .any(|d| d == field || (field == "happens" && matches!(d.as_str(), "start" | "scheduled" | "due")))
    }
}

pub fn urgency(task: &TaskLine, today: NaiveDate) -> f64 {
    let due = task.due.map_or(0., |d| 8.8 - (d - today).num_days().clamp(-7, 14) as f64 * 3.2 / 7.);
    let priority = PRIORITIES.iter().find(|p| p.0 == task.priority).map_or(0., |p| p.2);
    due + priority + if task.scheduled.is_some_and(|d| d <= today) { 5. } else { 0. }
        - if task.start.is_some_and(|d| d > today) { 3. } else { 0. }
}

pub type Evaluator<'a> = dyn Fn(&str, &TaskItem) -> Option<Value> + 'a;
#[derive(Default)]
pub struct Context<'a> {
    pub statuses: StatusSet,
    pub evaluate: Option<&'a Evaluator<'a>>,
    pub search: &'a str,
}

impl Context<'_> {
    fn status(&self, item: &TaskItem) -> (StatusType, &str) {
        self.statuses
            .statuses
            .iter()
            .find(|s| s.symbol == item.task.status)
            .map_or((StatusType::Todo, "Todo"), |s| (s.kind, &s.name))
    }
    fn done(&self, item: &TaskItem) -> bool {
        matches!(self.status(item).0, StatusType::Done | StatusType::Cancelled | StatusType::NonTask)
    }
}

#[derive(Clone, Debug)]
pub struct Defaults {
    pub today: NaiveDate,
    pub file: Option<VaultPath>,
    pub properties: Map<String, Value>,
    pub global: String,
    pub presets: BTreeMap<String, String>,
    pub count_at_top: bool,
}

impl Default for Defaults {
    fn default() -> Self {
        let presets = [
            ("this_file","path includes {{query.file.path}}"),
            ("this_folder","folder includes {{query.file.folder}}"),
            ("this_folder_only","folder is {{query.file.folder}}"),
            ("this_root","root includes {{query.file.root}}"),
            ("hide_date_fields","hide due date\nhide scheduled date\nhide start date\nhide created date\nhide done date\nhide cancelled date"),
            ("hide_non_date_fields","hide id\nhide depends on\nhide recurrence rule\nhide on completion\nhide priority"),
            ("hide_query_elements","hide toolbar\nhide postpone button\nhide edit button\nhide backlink\nhide task count"),
            ("hide_everything","preset hide_date_fields\npreset hide_non_date_fields\npreset hide_query_elements"),
        ].into_iter().map(|(k,v)|(k.into(),v.into())).collect();
        Self {
            today: Local::now().date_naive(),
            file: None,
            properties: Map::new(),
            global: String::new(),
            presets,
            count_at_top: false,
        }
    }
}

/// Add editable file controls without changing existing settings.
pub fn add_file_defaults(properties: &mut Map<String, Value>) {
    for key in ["TQ_explain", "TQ_extra_instructions", "TQ_short_mode"] {
        properties.entry(key).or_insert(Value::Null);
    }
    for element in ELEMENTS {
        properties.entry(format!("TQ_show_{}", element.replace(' ', "_"))).or_insert(Value::Null);
    }
}

fn file_field<'a>(path: &'a VaultPath, key: &str) -> Option<&'a str> {
    let full = path.as_str();
    Some(match key {
        "filename" => path.file_name(),
        "filenameWithoutExtension" => path.stem(),
        "path" => full,
        "pathWithoutExtension" => full.rsplit_once('.').map_or(full, |(stem, _)| stem),
        "root" | "folder" => {
            let pos = if key == "root" { full.find('/') } else { full.rfind('/') };
            pos.and_then(|n| full.get(..=n)).unwrap_or("/")
        }
        _ => return None,
    })
}

fn value_text(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_owned)
}

impl Defaults {
    fn file_instructions(&self) -> String {
        let mut lines = Vec::new();
        for (k, v) in &self.properties {
            let Some(on) = v.as_bool() else { continue };
            match k.as_str() {
                "TQ_explain" if on => lines.push("explain".into()),
                "TQ_short_mode" => lines.push(if on { "short mode" } else { "full mode" }.into()),
                _ => {
                    if let Some(name) = k.strip_prefix("TQ_show_") {
                        lines.push(format!("{} {}", if on { "show" } else { "hide" }, name.replace('_', " ")));
                    }
                }
            }
        }
        if let Some(extra) = self.properties.get("TQ_extra_instructions").and_then(Value::as_str) {
            lines.push(extra.into());
        }
        lines.join("\n")
    }

    fn variable(&self, name: &str) -> Result<String, String> {
        if let Some(preset) = name.strip_prefix("preset.") {
            if let Some(text) = self.presets.get(preset) {
                return Ok(text.clone());
            }
            let matching = |k: &str| k.to_lowercase().contains(&preset.to_lowercase());
            let partial = self.presets.keys().any(|k| matching(k));
            let list = self
                .presets
                .iter()
                .filter(|(k, _)| !partial || matching(k))
                .map(|(k, v)| format!("{k}: {}", v.lines().next().unwrap_or_default()))
                .collect::<Vec<_>>()
                .join("\n");
            return Err(format!("Unknown preset {preset}\n{list}"));
        }
        if let Some(key) = name.strip_prefix("query.file.") {
            let (expr, fallback) =
                key.split_once("??").map_or((key, "null"), |(key, f)| (key.trim(), f.trim().trim_matches(['\'', '"'])));
            for method in ["property(", "hasProperty("] {
                if let Some(arg) = expr.strip_prefix(method).and_then(|s| s.strip_suffix(')')) {
                    let value = self.properties.get(arg.trim().trim_matches(['\'', '"']));
                    if method == "hasProperty(" {
                        return Ok(value.is_some().to_string());
                    }
                    return Ok(value.filter(|v| !v.is_null()).map_or_else(|| fallback.into(), value_text));
                }
            }
            if let Some(v) = self.file.as_ref().and_then(|p| file_field(p, key)) {
                return Ok(v.into());
            }
        }
        Err(format!("Unknown property: {name}"))
    }

    fn expand(&self, source: &str) -> Result<String, String> {
        let mut input = source.to_string();
        for _ in 0..32 {
            let mut output = String::new();
            let mut more = false;
            for line in input.lines() {
                let mut rest = line.trim_start();
                if rest.starts_with('#') {
                    continue;
                }
                let mut expanded = String::new();
                while let Some((before, after)) = rest.split_once("{{") {
                    expanded.push_str(before);
                    let (name, tail) = after.split_once("}}").ok_or("Unclosed placeholder")?;
                    if !name.starts_with('!') {
                        expanded.push_str(&self.variable(name.trim())?);
                        more = true;
                    }
                    rest = tail;
                    if expanded.len() > 1_000_000 {
                        return Err("Excessive preset expansion".into());
                    }
                }
                expanded.push_str(rest);
                if let Some(name) = prefix(expanded.trim_start(), "preset ") {
                    output.push_str(&self.variable(&format!("preset.{}", name.trim()))?);
                    more = true;
                } else {
                    output.push_str(&expanded);
                }
                output.push('\n');
                if output.len() > 1_000_000 {
                    return Err("Excessive preset expansion".into());
                }
            }
            if !more {
                return Ok(output);
            }
            input = output;
        }
        Err("Recursive preset expansion".into())
    }
}

fn instructions(source: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut current = String::new();
    for line in source.lines() {
        let line = line.trim_start();
        if line.is_empty() {
            continue;
        }
        if let Some(part) = line.strip_suffix('\\') {
            current.push_str(part.trim_end());
            if !part.ends_with('\\') {
                current.push(' ');
                continue;
            }
        } else {
            current.push_str(line.trim_end());
        }
        result.push(std::mem::take(&mut current));
    }
    if !current.is_empty() {
        result.push(current.trim_end().into());
    }
    result
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub instruction: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub field: String,
    pub reverse: bool,
    pub expression: Option<String>,
    pub tag_number: usize,
}

#[derive(Debug, Default)]
pub struct Layout {
    pub columns: Option<Key>,
    pub short: bool,
    pub explain: bool,
    pub count_at_top: bool,
    switches: BTreeMap<String, bool>,
}

impl Layout {
    pub fn visible(&self, element: &str) -> bool {
        if element == "nested backlink" && !self.visible("backlink") {
            return false;
        }
        self.switches.get(element).copied().unwrap_or(!matches!(element, "tree" | "urgency" | "group count"))
    }
}

#[derive(Debug, Default)]
pub struct Query {
    pub layout: Layout,
    pub sorts: Vec<Key>,
    pub groups: Vec<Key>,
    pub limit: Option<usize>,
    pub group_limit: Option<usize>,
    today: NaiveDate,
    filters: Vec<Filter>,
    explanation: Vec<String>,
}

pub fn parse(source: &str, defaults: &Defaults) -> Result<Query, Vec<Error>> {
    let mut query = Query { today: defaults.today, ..Query::default() };
    query.layout.count_at_top = defaults.count_at_top;
    let mut errors = Vec::new();
    let mut expand = |source: &str| match defaults.expand(source) {
        Ok(text) => instructions(&text),
        Err(message) => {
            errors.push(Error { instruction: source.into(), message });
            Vec::new()
        }
    };
    let file = defaults.file_instructions();
    let mut local = expand(&file);
    local.extend(expand(source));
    let ignore = local.iter().any(|line| line.eq_ignore_ascii_case("ignore global query"));
    let mut lines = Vec::new();
    if !ignore && !defaults.global.is_empty() {
        query.explanation.push(format!("Global query: {}", defaults.global));
        lines = expand(&defaults.global);
    }
    if !file.is_empty() {
        query.explanation.push(format!("File defaults: {file}"));
    }
    query.explanation.push(format!("Query: {source}\nEffective instructions for {}:", defaults.today));
    lines.extend(local);
    for line in lines {
        query.explanation.push(line.clone());
        if let Err(message) = query.instruction(&line) {
            errors.push(Error { instruction: line, message });
        }
    }
    if errors.is_empty() { Ok(query) } else { Err(errors) }
}

fn prefix<'a>(s: &'a str, p: &str) -> Option<&'a str> {
    s.get(..p.len()).filter(|v| v.eq_ignore_ascii_case(p))?;
    Some(s.get(p.len()..)?.trim_start())
}

fn key(text: &str, group: bool) -> Result<Key, String> {
    let mut key = Key { field: String::new(), reverse: false, expression: None, tag_number: 1 };
    if let Some(expr) = prefix(text, "function ") {
        let reverse = prefix(expr, "reverse ");
        key.reverse = reverse.is_some();
        key.expression = Some(reverse.unwrap_or(expr).into());
        key.field = "function".into();
        return Ok(key);
    }
    let lower = text.to_ascii_lowercase();
    let mut words = lower.split_whitespace();
    let field = words.next().ok_or("Missing key")?;
    let common = matches!(
        field,
        "status"
            | "status.name"
            | "status.type"
            | "id"
            | "happens"
            | "priority"
            | "estimate"
            | "urgency"
            | "recurring"
            | "path"
            | "filename"
            | "heading"
    ) || DATES.contains(&field);
    let valid = if group {
        matches!(field, "recurrence" | "tags" | "root" | "folder" | "backlink")
    } else {
        matches!(field, "description" | "random" | "tag")
    };
    if !(common || valid) {
        return Err(format!("Unknown key {field}"));
    }
    key.field = field.into();
    let mut numbered = false;
    for word in words {
        if word == "reverse" && !key.reverse {
            key.reverse = true;
        } else if field == "tag" && !numbered {
            key.tag_number = word.parse().ok().filter(|n| *n > 0).ok_or("Tag numbers start at 1")?;
            numbered = true;
        } else {
            return Err(format!("Unexpected key modifier {word}"));
        }
    }
    Ok(key)
}

impl Query {
    pub fn explain(&self) -> String {
        self.explanation.join("\n")
    }

    fn instruction(&mut self, line: &str) -> Result<(), String> {
        let lower = line.to_ascii_lowercase();
        match lower.as_str() {
            "ignore global query" => {}
            "short mode" => self.layout.short = true,
            "full mode" => self.layout.short = false,
            "explain" => self.layout.explain = true,
            "view list" => self.layout.columns = None,
            _ if lower.starts_with("show ") || lower.starts_with("hide ") => {
                let (action, element) = lower.split_once(' ').ok_or("Missing element")?;
                let element = if element == "backlinks" { "backlink" } else { element };
                if !ELEMENTS.contains(&element) {
                    return Err(format!("Unknown element {element}"));
                }
                self.layout.switches.insert(element.into(), action == "show");
            }
            _ if lower.starts_with("limit ") => {
                let limit = lower.trim_start_matches("limit ");
                let groups = limit.strip_prefix("groups ");
                let n = groups
                    .unwrap_or(limit)
                    .trim_start_matches("to ")
                    .trim_end_matches(" tasks")
                    .parse()
                    .map_err(|_| "Invalid limit")?;
                if groups.is_some() {
                    self.group_limit = Some(n);
                } else {
                    self.limit = Some(n);
                }
            }
            _ => {
                if let Some(k) = prefix(line, "sort by ") {
                    self.sorts.push(key(k, false)?);
                } else if let Some(k) = prefix(line, "group by ") {
                    self.groups.push(key(k, true)?);
                } else if let Some(k) = prefix(line, "view columns by ") {
                    self.layout.columns = Some(key(k, true)?);
                } else {
                    let filter = boolean(line, None, self.today, 0)?;
                    self.explanation.push(format!("  {filter:?}"));
                    self.filters.push(filter);
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug)]
enum Filter {
    Not(Box<Self>),
    Binary(&'static str, Box<Self>, Box<Self>),
    Flag(String),
    Status(StatusType),
    Priority(String, Priority),
    Estimate(String, u32),
    Text(String, Matcher),
    Date(String, String, NaiveDateTime, NaiveDateTime),
    Function(String),
}

#[derive(Debug)]
enum Matcher {
    Contains(String),
    Equal(String),
    Regex(Box<Regex>),
}

impl Matcher {
    fn matches(&self, value: &str) -> bool {
        match self {
            Self::Contains(s) => value.to_lowercase().contains(s),
            Self::Equal(s) => value == s,
            Self::Regex(r) => r.is_match(value).unwrap_or(false),
        }
    }
}

fn regex(input: &str) -> Result<Matcher, String> {
    let (pattern, flags) = input.strip_prefix('/').and_then(|s| s.rsplit_once('/')).ok_or("Expected /pattern/flags")?;
    let mut seen = HashSet::new();
    if !flags.chars().all(|c| "dgimsuvy".contains(c) && seen.insert(c)) || (flags.contains('u') && flags.contains('v'))
    {
        return Err("Invalid regular expression flags".into());
    }
    let mut pattern = pattern.replace(r"\/", "/");
    if flags.contains('y') {
        pattern = format!(r"\A(?:{pattern})");
    }
    let re = RegexBuilder::new(&pattern)
        .case_insensitive(flags.contains('i'))
        .multi_line(flags.contains('m'))
        .dot_matches_new_line(flags.contains('s'))
        .build()
        .map_err(|e| e.to_string())?;
    Ok(Matcher::Regex(Box::new(re)))
}

fn negate(filter: Filter, negative: bool) -> Filter {
    if negative { Filter::Not(Box::new(filter)) } else { filter }
}

/// Only scan operators between complete delimited terms, never inside text or function operands.
fn boolean(line: &str, delim: Option<char>, today: NaiveDate, depth: u8) -> Result<Filter, String> {
    if depth > 96 {
        return Err("Boolean expression too deep".into());
    }
    let text = line.trim();
    let body = prefix(text, "not ").unwrap_or(text);
    let Some(open @ ('(' | '[' | '{' | '"')) = body.chars().next() else {
        return atom(text, today);
    };
    if delim.is_some_and(|d| d != open) {
        return Err("Mixed delimiters".into());
    }
    let close = match open {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        _ => '"',
    };
    let mut level = 0usize;
    let mut split = None;
    for (i, c) in text.char_indices() {
        if c == close && level > 0 {
            level -= 1;
            if level == 0 {
                let tail = text.get(i + 1..).ok_or("Bad delimiter")?.trim_start();
                if tail.is_empty() {
                    break;
                }
                let (rank, op, right) = ["OR ", "AND ", "XOR "]
                    .into_iter()
                    .enumerate()
                    .find_map(|(rank, op)| prefix(tail, op).map(|s| (rank, op, s)))
                    .ok_or("Expected Boolean operator")?;
                if !prefix(right, "not ").unwrap_or(right).starts_with(open) {
                    return Err("All operands must use the same delimiters".into());
                }
                if split.is_none_or(|(best, _, _, _)| rank <= best) {
                    split = Some((rank, op, i + 1, right));
                }
            }
        } else if c == open {
            level += 1;
        }
    }
    if level != 0 {
        return Err("Unclosed Boolean filter".into());
    }
    let nested = |s| boolean(s, Some(open), today, depth + 1);
    if let Some((_, op, end, right)) = split {
        return Ok(Filter::Binary(
            op,
            Box::new(nested(text.get(..end).ok_or("Bad operand")?)?),
            Box::new(nested(right)?),
        ));
    }
    let inner = body.strip_prefix(open).and_then(|s| s.strip_suffix(close)).ok_or("Expected wrapped filter")?;
    Ok(negate(nested(inner)?, body != text))
}

fn date_field(field: &str) -> bool {
    DATES.contains(&field) || field == "happens"
}
fn atom(text: &str, today: NaiveDate) -> Result<Filter, String> {
    if let Some(expr) = prefix(text, "filter by function ") {
        return Ok(Filter::Function(expr.into()));
    }
    let lower = text.to_ascii_lowercase();
    let line = lower.as_str();
    if matches!(
        line,
        "done"
            | "not done"
            | "exclude sub-items"
            | "is recurring"
            | "is not recurring"
            | "is blocked"
            | "is not blocked"
            | "is blocking"
            | "is not blocking"
    ) {
        return Ok(negate(Filter::Flag(line.replace("not ", "")), line.contains("not ")));
    }
    if let Some(name) = line.strip_prefix("has ").or_else(|| line.strip_prefix("no "))
        && (matches!(name, "id" | "depends on" | "tags" | "estimate")
            || name.strip_suffix(" date").is_some_and(date_field))
    {
        return Ok(negate(Filter::Flag(name.into()), line.starts_with("no ")));
    }
    if line.strip_suffix(" date is invalid").is_some_and(date_field) {
        return Ok(Filter::Flag(lower));
    }
    if let Some(kind) = line.strip_prefix("status.type is ") {
        let target = kind.strip_prefix("not ").unwrap_or(kind);
        let (status, _) =
            STATUSES.into_iter().find(|(_, s)| s.eq_ignore_ascii_case(target)).ok_or("Invalid status type")?;
        return Ok(negate(Filter::Status(status), kind != target));
    }
    if let Some(condition) = line.strip_prefix("estimate ") {
        let condition = condition.strip_prefix("is ").unwrap_or(condition);
        let (op, value) = condition.rsplit_once(' ').unwrap_or(("=", condition));
        if !matches!(op, "=" | "not" | "above" | "below" | "less than" | "more than" | "<" | ">" | "<=" | ">=") {
            return Err("Invalid estimate comparison".into());
        }
        return Ok(Filter::Estimate(op.into(), crate::line::parse_estimate(value).ok_or("Invalid estimate")?));
    }
    if let Some(condition) = line.strip_prefix("priority is ") {
        let (op, name) = condition.split_once(' ').unwrap_or(("is", condition));
        if !matches!(op, "is" | "not" | "above" | "below") {
            return Err("Invalid priority comparison".into());
        }
        let (priority, _, _) = PRIORITIES.into_iter().find(|p| p.1 == name).ok_or("Invalid priority")?;
        return Ok(Filter::Priority(op.into(), priority));
    }
    let (field, rest) = line.split_once(' ').ok_or("Unknown instruction")?;
    let field = if field == "starts" { "start" } else { field };
    if date_field(field) {
        let (op, phrase) =
            ["in or before ", "on or before ", "in or after ", "on or after ", "before ", "after ", "in ", "on "]
                .into_iter()
                .find_map(|op| rest.strip_prefix(op).map(|s| (op.trim(), s)))
                .unwrap_or(("on", rest));
        let (phrase, time) = split_time(phrase);
        let (start, end) = parse_range(phrase, today).ok_or_else(|| format!("Invalid date: {phrase}"))?;
        let start = start.and_time(time.unwrap_or_default());
        let end = end.and_time(time.or_else(|| NaiveTime::from_hms_opt(23, 59, 59)).unwrap_or_default());
        return Ok(Filter::Date(field.into(), op.into(), start, end));
    }
    if !matches!(
        field,
        "status.name"
            | "id"
            | "description"
            | "recurrence"
            | "tag"
            | "tags"
            | "path"
            | "root"
            | "folder"
            | "filename"
            | "heading"
    ) {
        return Err(format!("Unknown filter {field}"));
    }
    let operand = text.split_once(' ').ok_or("Missing operand")?.1;
    for op in [
        "includes ",
        "include ",
        "does not include ",
        "do not include ",
        "regex matches ",
        "regex does not match ",
        "is ",
    ] {
        if let Some(value) = prefix(operand, op) {
            let matcher = if op.starts_with("regex") {
                regex(value)?
            } else if op == "is " && field == "folder" {
                Matcher::Equal(value.into())
            } else if op == "is " {
                return Err("Expected includes or regex".into());
            } else {
                Matcher::Contains(value.to_lowercase())
            };
            return Ok(negate(Filter::Text(field.into(), matcher), op.contains("not")));
        }
    }
    Err("Unknown text operator".into())
}

struct Dependencies<'a> {
    ids: HashSet<&'a str>,
    targets: HashSet<&'a str>,
}
impl<'a> Dependencies<'a> {
    fn new(tasks: &'a [TaskItem], ctx: &Context) -> Self {
        let mut ids = HashSet::new();
        let mut targets = HashSet::new();
        for item in tasks.iter().filter(|t| !t.list_item && !ctx.done(t)) {
            ids.extend(item.task.id.as_deref());
            targets.extend(item.task.depends_on.iter().map(String::as_str));
        }
        Self { ids, targets }
    }
}

impl Filter {
    fn matches(&self, item: &TaskItem, ctx: &Context, deps: &Dependencies) -> bool {
        let task = &item.task;
        let test = |f: &Self| f.matches(item, ctx, deps);
        match self {
            Self::Not(inner) => !test(inner),
            Self::Binary(op, left, right) => match *op {
                "OR " => test(left) || test(right),
                "XOR " => test(left) ^ test(right),
                _ => test(left) && test(right),
            },
            Self::Status(kind) => ctx.status(item).0 == *kind,
            Self::Estimate(op, n) => task.estimate.is_some_and(|m| match op.as_str() {
                "above" | "more than" | ">" => m > *n,
                "below" | "less than" | "<" => m < *n,
                ">=" => m >= *n,
                "<=" => m <= *n,
                "not" => m != *n,
                _ => m == *n,
            }),
            Self::Priority(op, p) => match op.as_str() {
                "above" => task.priority < *p,
                "below" => task.priority > *p,
                "not" => task.priority != *p,
                _ => task.priority == *p,
            },
            Self::Function(expr) => ctx.evaluate.and_then(|eval| eval(expr, item)) == Some(Value::Bool(true)),
            Self::Flag(name) => match name.as_str() {
                "done" => ctx.done(item),
                "exclude sub-items" => item.parent.is_none() && !task.prefix.starts_with(char::is_whitespace),
                "id" => task.id.is_some(),
                "estimate" => task.estimate.is_some(),
                "depends on" => !task.depends_on.is_empty(),
                "tags" => item.tags().next().is_some(),
                "is recurring" => task.recurrence.is_some(),
                "is blocked" => !ctx.done(item) && task.depends_on.iter().any(|id| deps.ids.contains(id.as_str())),
                "is blocking" => !ctx.done(item) && task.id.as_deref().is_some_and(|id| deps.targets.contains(id)),
                other => {
                    if let Some(field) = other.strip_suffix(" date is invalid") {
                        item.invalid(field)
                    } else {
                        let field = other.trim_end_matches(" date");
                        item.date(field).is_some() || item.invalid(field)
                    }
                }
            },
            Self::Text(field, matcher) => {
                let value = match field.as_str() {
                    "tag" | "tags" => return item.tags().any(|s| matcher.matches(s)),
                    "description" => &task.description,
                    "status.name" => ctx.status(item).1,
                    "id" => task.id.as_deref().unwrap_or_default(),
                    "recurrence" => task.recurrence.as_deref().unwrap_or_default(),
                    "heading" => item.heading.as_deref().unwrap_or_default(),
                    key => file_field(&item.path, key).unwrap_or_default(),
                };
                matcher.matches(value)
            }
            Self::Date(field, op, start, end) => {
                let check = |d: NaiveDateTime| match op.as_str() {
                    "before" => d < *start,
                    "after" => d > *end,
                    "on or before" | "in or before" => d <= *end,
                    "on or after" | "in or after" => d >= *start,
                    _ => d >= *start && d <= *end,
                };
                if field == "happens" {
                    ["start", "scheduled", "due"].into_iter().filter_map(|f| item.date(f)).any(check)
                } else {
                    item.date(field).map_or_else(|| field == "start" && !item.invalid(field), check)
                }
            }
        }
    }
}

/// The only writable column types. A missing date column clears the field.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum ColumnEdit {
    Priority(Priority),
    Date(String, Option<NaiveDate>),
}

impl ColumnEdit {
    pub fn apply(&self, item: &mut TaskItem) {
        let task = &mut item.task;
        match self {
            Self::Priority(p) => task.priority = *p,
            Self::Date(field, value) => {
                let Some(slot) = named_date(field) else { return };
                slot.set(task, *value);
                item.invalid_dates.retain(|d| d != field);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    Invalid,
    Number(i64),
    Date(NaiveDateTime),
    Text(String),
    Random(u64),
    Missing,
}

impl Rank {
    // Same ordering transform as f64::total_cmp. Only finite JSON numbers and urgency scores here.
    fn number(value: f64) -> Self {
        let bits = value.to_bits() as i64;
        Self::Number(if bits < 0 { bits ^ i64::MAX } else { bits })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Label {
    rank: Rank,
    reverse: bool,
    text: String,
    edit: Option<ColumnEdit>,
}
impl Ord for Label {
    fn cmp(&self, other: &Self) -> Ordering {
        let order = self.reverse.cmp(&other.reverse);
        if !order.is_eq() {
            return order;
        }
        let order = (&self.rank, &self.text, &self.edit).cmp(&(&other.rank, &other.text, &other.edit));
        if self.reverse { order.reverse() } else { order }
    }
}
impl PartialOrd for Label {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Key {
    fn labels(&self, item: &TaskItem, ctx: &Context, today: NaiveDate, random: &RandomState) -> Vec<Label> {
        let task = &item.task;
        let field = self.field.as_str();
        let label = |rank, text, edit| Label { rank, text, edit, reverse: self.reverse };
        let text = |s: &str| label(Rank::Text(s.to_lowercase()), s.to_owned(), None);
        let flag =
            |b: bool, yes: &str, no: &str| label(Rank::Number(i64::from(!b)), if b { yes } else { no }.into(), None);
        let result = match field {
            "function" => {
                let value = self
                    .expression
                    .as_ref()
                    .and_then(|expr| ctx.evaluate.and_then(|eval| eval(expr, item)))
                    .unwrap_or_default();
                let values = match value {
                    Value::Array(values) => values,
                    _ => vec![value],
                };
                return values
                    .into_iter()
                    .map(|v| match v {
                        Value::Null => label(Rank::Missing, String::new(), None),
                        Value::Number(n) => label(Rank::number(n.as_f64().unwrap_or_default()), n.to_string(), None),
                        _ => text(&value_text(&v)),
                    })
                    .collect();
            }
            "status" => flag(!ctx.done(item), "Todo", "Done"),
            "status.name" => text(ctx.status(item).1),
            "status.type" => {
                let (i, (_, name)) = STATUSES
                    .iter()
                    .enumerate()
                    .find(|(_, s)| s.0 == ctx.status(item).0)
                    .unwrap_or((1, &(StatusType::Todo, "TODO")));
                label(Rank::Number(i as i64), (*name).into(), None)
            }
            "estimate" => match task.estimate {
                Some(m) => label(Rank::Number(m.into()), crate::line::format_estimate(m), None),
                None => label(Rank::Missing, "No estimate".into(), None),
            },
            "priority" => {
                let name = PRIORITIES.iter().find(|p| p.0 == task.priority).map_or("none", |p| p.1);
                label(Rank::Number(task.priority as i64), name.into(), Some(ColumnEdit::Priority(task.priority)))
            }
            "urgency" => {
                let u = urgency(task, today);
                label(Rank::number(-u), format!("{u:.2}"), None)
            }
            "recurring" => flag(task.recurrence.is_some(), "Recurring", "Not Recurring"),
            "recurrence" => text(task.recurrence.as_deref().unwrap_or("No recurrence")),
            "id" => text(task.id.as_deref().unwrap_or_default()),
            "heading" => text(item.heading.as_deref().unwrap_or_default()),
            "backlink" => text(&item.backlink()),
            "description" => text(&plain(&task.description)),
            "random" => label(Rank::Random(random.hash_one((&item.path, item.line))), String::new(), None),
            "tag" => item
                .tags()
                .nth(self.tag_number.saturating_sub(1))
                .map_or_else(|| label(Rank::Missing, String::new(), None), text),
            "tags" => return item.tags().map(text).collect(),
            _ if date_field(field) => {
                if item.invalid(field) {
                    label(Rank::Invalid, format!("Invalid {field} date"), None)
                } else {
                    let date = item.date(field);
                    let edit = (field != "happens").then(|| ColumnEdit::Date(field.into(), date.map(|d| d.date())));
                    label(
                        date.map_or(Rank::Missing, Rank::Date),
                        date.map_or_else(|| format!("No {field} date"), |d| d.date().to_string()),
                        edit,
                    )
                }
            }
            _ => text(file_field(&item.path, field).unwrap_or_default()),
        };
        vec![result]
    }
}

fn plain(text: &str) -> String {
    static MARKUP: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r"\[\[(?:[^\]|]+\|)?([^\]]+)\]\]|\[([^\]]+)\]\([^)]+\)|[*_~`]").ok());
    MARKUP.as_ref().map_or_else(|| text.into(), |re| re.replace_all(text, "$1$2").into_owned())
}

static DEFAULT_SORT: LazyLock<Vec<Key>> = LazyLock::new(|| {
    ["status.type", "urgency", "due", "priority", "path"].into_iter().filter_map(|s| key(s, false).ok()).collect()
});

#[derive(Debug)]
pub struct Row<'a> {
    pub item: &'a TaskItem,
    pub depth: usize,
}

#[derive(Debug)]
pub struct Group<'a> {
    /// From outermost to innermost. The first heading is the column in columns mode.
    pub headings: Vec<String>,
    pub column_edit: Option<ColumnEdit>,
    pub rows: Vec<Row<'a>>,
    /// Matching roots shown, excluding extra descendants.
    pub count: usize,
}

#[derive(Debug)]
pub struct Results<'a> {
    pub groups: Vec<Group<'a>>,
    pub total: usize,
    pub explanation: Option<String>,
}

impl Results<'_> {
    pub fn markdown(&self) -> String {
        let mut lines = Vec::new();
        lines.extend(self.explanation.iter().cloned());
        let mut previous: &[String] = &[];
        for group in &self.groups {
            let shared = previous.iter().zip(&group.headings).take_while(|(a, b)| a == b).count();
            for (i, h) in group.headings.iter().enumerate().skip(shared) {
                lines.push(format!("{} {h}", "#".repeat((i + 1).min(6))));
            }
            previous = &group.headings;
            for row in &group.rows {
                let item = row.item;
                let task = &item.task;
                let source = if !item.markdown.is_empty() {
                    item.markdown.trim_start().to_owned()
                } else if item.list_item {
                    format!("- {}", task.description)
                } else {
                    format!("- [{}] {}", task.status, task.description)
                };
                lines.push(format!("{}{source}", "    ".repeat(row.depth)));
            }
        }
        lines.join("\n")
    }
}

pub fn diagnostics(errors: &[Error]) -> String {
    errors.iter().map(|e| format!("{}: {}", e.instruction, e.message)).collect::<Vec<_>>().join("\n")
}

type Source<'a> = (&'a VaultPath, usize);
#[derive(Default)]
struct Tree<'a> {
    children: HashMap<Source<'a>, Vec<&'a TaskItem>>,
}
impl<'a> Tree<'a> {
    fn roots(tasks: &'a [TaskItem], matches: &mut Vec<&'a TaskItem>) -> Self {
        let mut tree = Self::default();
        let mut parents = HashMap::new();
        for task in tasks {
            // Source parents always precede their children. Ignore malformed cycles.
            if let Some(line) = task.parent.filter(|line| *line < task.line) {
                tree.children.entry((&task.path, line)).or_default().push(task);
                parents.insert((&task.path, task.line), line);
            }
        }
        for children in tree.children.values_mut() {
            children.sort_by_key(|t| t.line);
        }
        let selected: HashSet<_> = matches.iter().map(|t| (&t.path, t.line)).collect();
        matches.retain(|t| {
            let mut line = t.line;
            while let Some(&parent) = parents.get(&(&t.path, line)) {
                if selected.contains(&(&t.path, parent)) {
                    return false;
                }
                line = parent;
            }
            true
        });
        tree
    }
    fn append(&self, item: &'a TaskItem, rows: &mut Vec<Row<'a>>) {
        let mut pending = vec![(item, 0)];
        while let Some((item, depth)) = pending.pop() {
            rows.push(Row { item, depth });
            if let Some(children) = self.children.get(&(&item.path, item.line)) {
                pending.extend(children.iter().rev().map(|&child| (child, depth + 1)));
            }
        }
    }
}

impl Query {
    fn matching<'a>(&self, tasks: &'a [TaskItem], ctx: &Context) -> Vec<&'a TaskItem> {
        let deps = Dependencies::new(tasks, ctx);
        let needle = ctx.search.to_lowercase();
        tasks
            .iter()
            .filter(|t| {
                !t.list_item
                    && (needle.is_empty() || t.task.description.to_lowercase().contains(&needle))
                    && self.filters.iter().all(|f| f.matches(t, ctx, &deps))
            })
            .collect()
    }

    pub fn run<'a>(&self, tasks: &'a [TaskItem], ctx: &Context) -> Results<'a> {
        let mut matches = self.matching(tasks, ctx);
        let tree = if self.layout.visible("tree") { Tree::roots(tasks, &mut matches) } else { Tree::default() };
        let random = RandomState::new();
        matches.sort_by_cached_key(|item| {
            self.sorts
                .iter()
                .chain(DEFAULT_SORT.iter())
                .flat_map(|k| k.labels(item, ctx, self.today, &random))
                .collect::<Vec<_>>()
        });
        if let Some(limit) = self.limit {
            matches.truncate(limit);
        }
        let total = matches.len();
        let mut leaves = BTreeMap::<Vec<Label>, Vec<&TaskItem>>::new();
        // Repeating a multi-valued key (e.g. column and group by tags) must not multiply its memberships.
        let mut seen = HashSet::new();
        let keys = self
            .layout
            .columns
            .iter()
            .chain(&self.groups)
            .filter(|k| seen.insert((&k.field, &k.expression)))
            .collect::<Vec<_>>();
        for item in matches {
            let mut paths = vec![Vec::new()];
            for key in &keys {
                let mut labels = key.labels(item, ctx, self.today, &random);
                if labels.is_empty() {
                    labels.push(Label {
                        rank: Rank::Missing,
                        reverse: key.reverse,
                        text: format!("No {}", key.field),
                        edit: None,
                    });
                }
                labels.sort();
                labels.dedup();
                if let [label] = labels.as_slice() {
                    for path in &mut paths {
                        path.push(label.clone());
                    }
                    continue;
                }
                let mut next = Vec::new();
                for path in paths {
                    for label in &labels {
                        let mut child = path.clone();
                        child.push(label.clone());
                        next.push(child);
                    }
                }
                paths = next;
            }
            for path in paths {
                leaves.entry(path).or_default().push(item);
            }
        }
        let groups = leaves
            .into_iter()
            .map(|(path, mut items)| {
                if !path.is_empty()
                    && let Some(n) = self.group_limit
                {
                    items.truncate(n);
                }
                let column_edit = self.layout.columns.as_ref().and_then(|_| path.first()?.edit.clone());
                let headings = path.into_iter().map(|label| label.text).collect();
                let mut rows = Vec::new();
                for item in &items {
                    tree.append(item, &mut rows);
                }
                Group { headings, column_edit, count: items.len(), rows }
            })
            .collect();
        Results { groups, total, explanation: self.layout.explain.then(|| self.explain()) }
    }

    /// Run on the global query to search open tasks. The host persists the user's matching mode.
    pub fn quick_search<'a>(
        &self,
        tasks: &'a [TaskItem],
        ctx: &Context,
        search: &str,
        fuzzy: bool,
    ) -> Vec<&'a TaskItem> {
        let needle = search.to_lowercase();
        let random = RandomState::new();
        let mut hits = self
            .matching(tasks, ctx)
            .into_iter()
            .filter(|t| !ctx.done(t))
            .filter_map(|t| {
                let description = t.task.description.to_lowercase();
                let score = if fuzzy {
                    fuzzy_score(&description, &needle)?
                } else {
                    description.contains(&needle).then_some((0, 0))?
                };
                Some((score, plain(&description), t))
            })
            .collect::<Vec<_>>();
        hits.sort_by_cached_key(|(score, description, t)| {
            (
                *score,
                description.clone(),
                DEFAULT_SORT.iter().flat_map(|k| k.labels(t, ctx, self.today, &random)).collect::<Vec<_>>(),
            )
        });
        hits.into_iter().map(|(_, _, t)| t).collect()
    }
}

fn fuzzy_score(text: &str, needle: &str) -> Option<(usize, usize)> {
    let mut chars = needle.chars();
    let Some(first) = chars.next() else {
        return Some((0, 0));
    };
    let mut best = None;
    for (start, _) in text.match_indices(first) {
        let mut tail = text.get(start + first.len_utf8()..)?.chars();
        let mut gaps = 0;
        if chars.clone().all(|c| {
            tail.position(|ch| ch == c).is_some_and(|n| {
                gaps += n;
                true
            })
        }) {
            let score = (gaps, start);
            if best.is_none_or(|b| score < b) {
                best = Some(score);
            }
            if gaps == 0 {
                break;
            }
        }
    }
    best
}
