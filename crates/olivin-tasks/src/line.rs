//! Markdown checkbox lines. The caller supplies only lines in Markdown prose, not code or comments.
use std::collections::HashSet;
use std::fmt::Write;
use std::path::Path;

use chrono::{Local, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta, Timelike};
use olivin_core::VaultPath;

use crate::{Dialect, Priority, Status, StatusSet, StatusType, TaskLine, recur::Rule};

const PRIORITIES: [(Priority, &str, &str); 6] = [
    (Priority::Highest, "🔺", "highest"),
    (Priority::High, "⏫", "high"),
    (Priority::Medium, "🔼", "medium"),
    (Priority::Normal, "", "normal"),
    (Priority::Low, "🔽", "low"),
    (Priority::Lowest, "⏬", "lowest"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DateField {
    Created,
    Start,
    Scheduled,
    Due,
    Cancelled,
    Done,
}
use DateField::*;

const DATES: [(DateField, &str, &str); 6] = [
    (Created, "➕", "created"),
    (Start, "🛫", "start"),
    (Scheduled, "⏳", "scheduled"),
    (Due, "📅", "due"),
    (Cancelled, "❌", "cancelled"),
    (Done, "✅", "completion"),
];

impl DateField {
    pub fn get(self, t: &TaskLine) -> Option<NaiveDate> {
        match self {
            Created => t.created,
            Start => t.start,
            Scheduled => t.scheduled,
            Due => t.due,
            Cancelled => t.cancelled,
            Done => t.done,
        }
    }
    pub fn set(self, t: &mut TaskLine, date: Option<NaiveDate>) {
        if date.is_none() {
            t.times.remove(&self);
        }
        match self {
            Created => t.created = date,
            Start => t.start = date,
            Scheduled => t.scheduled = date,
            Due => t.due = date,
            Cancelled => t.cancelled = date,
            Done => t.done = date,
        }
    }
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

fn tag(word: &str) -> Option<&str> {
    let body = word.strip_prefix('#')?;
    let end = body.find(|c| "!@#$%^&*(),.?\":{}|<>".contains(c)).unwrap_or(body.len());
    if end == 0 { None } else { word.get(..=end) }
}

pub fn tags(task: &TaskLine) -> impl Iterator<Item = &str> {
    task.description.split_whitespace().filter_map(tag)
}

pub fn date_field(key: &str) -> Option<DateField> {
    if key == "done" {
        return Some(Done);
    }
    DATES.iter().find(|(_, sign, name)| key == *sign || key == *name).map(|d| d.0)
}

fn inline(text: &str) -> Option<(&str, &str)> {
    let body = text
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .or_else(|| text.strip_prefix('(')?.strip_suffix(')'))?;
    let (key, value) = body.split_once("::")?;
    Some((key.trim(), value.trim()))
}

fn emoji(text: &str) -> Option<(&str, &str)> {
    let sign = text.get(..text.chars().next()?.len_utf8())?;
    let value = text.strip_prefix(sign)?.trim_start_matches('\u{fe0f}').trim_start();
    Some((sign, value))
}

// Only consume a delimited value, not any prose following it.
fn read_field(task: &mut TaskLine, raw: &str, dialect: Dialect) -> bool {
    let Some((key, value)) = (match dialect {
        Dialect::Emoji => emoji(raw),
        Dialect::Dataview => inline(raw),
    }) else {
        return false;
    };
    if let Some(field) = date_field(key) {
        let (value, time) = split_time(value);
        let value = unlinked(value);
        if dialect == Dialect::Emoji && (value.len() != 10 || value.contains(char::is_whitespace)) {
            return false;
        }
        if field.get(task).is_none()
            && value.len() == 10
            && let Ok(day) = value.parse()
        {
            field.set(task, Some(day));
            if let Some(time) = time {
                task.times.insert(field, time);
            }
            return true;
        }
    } else if let Some((priority, _, _)) = PRIORITIES
        .iter()
        .find(|(_, sign, name)| (key == *sign && value.is_empty()) || (key == "priority" && value == *name))
    {
        if task.priority == Priority::Normal {
            task.priority = *priority;
            return true;
        }
    } else {
        match key {
            "⏱" | "estimate" if task.estimate.is_none() && parse_estimate(value).is_some() => {
                task.estimate = parse_estimate(value);
                return true;
            }
            "🆔" | "id" if valid_id(value) && task.id.is_none() => {
                task.id = Some(value.into());
                return true;
            }
            "⛔" | "dependsOn" if value.split(',').all(|id| valid_id(id.trim())) && task.depends_on.is_empty() => {
                task.depends_on = value.split(',').map(|s| s.trim().into()).collect();
                return true;
            }
            "🔁" | "repeat" if Rule::parse(value).is_ok() && task.recurrence.is_none() => {
                task.recurrence = Some(value.into());
                return true;
            }
            "🏁" | "onCompletion" if matches!(value, "delete" | "keep") && task.on_completion.is_none() => {
                task.on_completion = Some(value.into());
                return true;
            }
            _ if dialect == Dialect::Emoji => return false,
            _ => {}
        }
    }
    task.unknown.push(raw.into());
    true
}

fn field_prefix<'a>(task: &mut TaskLine, text: &'a str, dialect: Dialect) -> Option<(&'a str, String)> {
    if text.starts_with(['[', '(']) {
        let end = if text.starts_with('[') { ']' } else { ')' };
        let mut close = text.find(end)?;
        if end == ']' && text.get(close..)?.starts_with("]]") && text.get(..close)?.contains("[[") {
            close += 2;
            close += text.get(close..)?.find(end)?;
        }
        let raw = text.get(..=close)?;
        let (key, _) = inline(raw)?;
        if key.contains(['[', '(', ']']) || !read_field(task, raw, dialect) {
            return None;
        }
        return Some((raw, key.into()));
    }
    let (sign, value) = emoji(text)?;
    let name = match sign {
        "⏱" => "estimate",
        "🆔" => "id",
        "⛔" => "dependsOn",
        "🔁" => "repeat",
        "🏁" => "onCompletion",
        "🔺" | "⏫" | "🔼" | "🔽" | "⏬" => "priority",
        _ => DATES.iter().find(|d| d.1 == sign)?.2,
    };
    let mut raw = if name == "priority" {
        text.split_whitespace().next()?
    } else if matches!(name, "repeat" | "dependsOn") {
        text
    } else {
        let mut words = value.split_whitespace();
        let first = words.next()?;
        let mut len = first.len();
        if date_field(sign).is_some()
            && let Some(clock) = words.next()
            && parse_clock(clock).is_some()
        {
            len += value.get(len..)?.find(clock)? + clock.len();
        }
        text.get(..text.len() - value.len() + len)?
    };
    loop {
        if read_field(task, raw, dialect) {
            return Some((raw, name.into()));
        }
        raw = raw.rsplit_once(char::is_whitespace)?.0.trim_end();
    }
}

pub fn parse(text: &str, _dialect: Dialect, global_filter: &str) -> Option<TaskLine> {
    parse_source(text, global_filter).map(|(task, _)| task)
}

/// The configured dialect is only a fallback for lines without fields.
pub fn dialect(text: &str, fallback: Dialect) -> Dialect {
    parse_source(text, "").and_then(|(_, dialect)| dialect).unwrap_or(fallback)
}

fn parse_source(text: &str, global_filter: &str) -> Option<(TaskLine, Option<Dialect>)> {
    let mut source = None;
    if !text.contains(global_filter) || text.contains('\n') {
        return None;
    }
    let list = text.trim_start_matches([' ', '\t', '>']);
    let after = if let Some(after) = list.strip_prefix(['-', '+', '*']) {
        after
    } else {
        let digits = list.trim_start_matches(|c: char| c.is_ascii_digit());
        if digits == list {
            return None;
        }
        digits.strip_prefix(['.', ')'])?
    };
    let checkbox = after.trim_start_matches([' ', '\t']);
    if checkbox == after {
        return None;
    }
    let status = checkbox.strip_prefix('[')?.chars().next()?;
    let body = checkbox.strip_prefix('[')?.strip_prefix(status)?.strip_prefix(']')?;
    if !body.is_empty() && !body.starts_with(char::is_whitespace) {
        return None;
    }
    let mut task = TaskLine {
        prefix: text.strip_suffix(list)?.into(),
        marker: list.strip_suffix(checkbox)?.into(),
        status,
        ..Default::default()
    };
    let mut rest = body.trim();
    let mut fragments = Vec::new();
    if let Some((before, id)) = rest.rsplit_once('^')
        && (before.is_empty() || before.ends_with(char::is_whitespace))
        && valid_id(id)
    {
        task.block_id = Some(id.into());
        rest = before.trim_end();
    }
    for (i, c) in rest.char_indices().rev() {
        if !matches!(
            c,
            '[' | '('
                | '🆔'
                | '⏱'
                | '⛔'
                | '🔺'
                | '⏫'
                | '🔼'
                | '🔽'
                | '⏬'
                | '🔁'
                | '🏁'
                | '➕'
                | '🛫'
                | '⏳'
                | '📅'
                | '❌'
                | '✅'
        ) {
            continue;
        }
        let Some((before, tail)) = rest.split_at_checked(i) else { continue };
        if !before.is_empty() && !before.ends_with(char::is_whitespace) {
            continue;
        }
        let dialect = if matches!(c, '[' | '(') { Dialect::Dataview } else { Dialect::Emoji };
        if let Some((raw, name)) = field_prefix(&mut task, tail, dialect) {
            source = Some(dialect);
            let fragment = tail.strip_prefix(raw)?.trim_start();
            fragments.push(fragment);
            task.field_layout.push((name, fragment.into()));
            rest = before.trim_end();
        }
    }
    if fragments.iter().all(|s| s.is_empty()) {
        task.field_layout.clear();
    }
    task.field_layout.reverse();
    task.description = std::iter::once(rest)
        .chain(fragments.into_iter().rev())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    task.unknown.reverse();
    Some((task, source))
}

pub fn parse_estimate(value: &str) -> Option<u32> {
    let (hours, rest) = match value.split_once('h') {
        Some((h, rest)) => (h.parse::<u32>().ok()?.checked_mul(60)?, rest),
        None => (0, value),
    };
    if rest.is_empty() && !value.is_empty() {
        return Some(hours);
    }
    hours.checked_add(rest.strip_suffix('m')?.parse().ok()?)
}

pub fn format_estimate(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h{m}m"),
    }
}

fn parse_clock(text: &str) -> Option<NaiveTime> {
    if text.len() != 5 {
        return None;
    }
    NaiveTime::parse_from_str(text, "%H:%M").ok()
}

pub fn split_time(value: &str) -> (&str, Option<NaiveTime>) {
    if let Some((date, clock)) = value.rsplit_once([' ', 'T', 't'])
        && let Some(time) = parse_clock(clock)
    {
        (date.trim_end(), Some(time))
    } else {
        (value, None)
    }
}

pub fn format_time(date: impl std::fmt::Display, time: Option<NaiveTime>, dialect: Dialect) -> String {
    let separator = if dialect == Dialect::Emoji { ' ' } else { 'T' };
    time.map_or_else(|| date.to_string(), |time| format!("{date}{separator}{}", time.format("%H:%M")))
}

fn unlinked(value: &str) -> &str {
    value.strip_prefix("[[").and_then(|v| v.strip_suffix("]]")).unwrap_or(value)
}

pub fn write(task: &TaskLine, dialect: Dialect) -> String {
    write_formatted(task, dialect, false)
}

pub fn write_formatted(task: &TaskLine, dialect: Dialect, linked_dates: bool) -> String {
    let mut text = format!("{}{}[{}]", task.prefix, task.marker, task.status);
    let mut fields: Vec<_> = task
        .unknown
        .iter()
        .map(|raw| {
            let name = inline(raw).or_else(|| emoji(raw)).map_or("", |(key, _)| key);
            (name, raw.clone())
        })
        .collect();
    let mut field = |sign: &str, name: &'static str, value: &str| {
        let raw = match dialect {
            Dialect::Emoji if name == "priority" => sign.into(),
            Dialect::Emoji => format!("{sign} {value}"),
            Dialect::Dataview => format!("[{name}:: {value}]"),
        };
        fields.push((name, raw));
    };
    if let Some(id) = &task.id {
        field("🆔", "id", id)
    }
    if !task.depends_on.is_empty() {
        field("⛔", "dependsOn", &task.depends_on.join(","))
    }
    if let Some((_, sign, name)) = PRIORITIES.iter().find(|p| p.0 == task.priority && p.0 != Priority::Normal) {
        field(sign, "priority", name)
    }
    if let Some(minutes) = task.estimate {
        field("⏱️", "estimate", &format_estimate(minutes));
    }
    if let Some(rule) = &task.recurrence {
        field("🔁", "repeat", rule)
    }
    if let Some(policy) = &task.on_completion {
        field("🏁", "onCompletion", policy)
    }
    for (date, sign, name) in DATES {
        if let Some(day) = date.get(task) {
            let value = if linked_dates { format!("[[{day}]]") } else { day.to_string() };
            field(sign, name, &format_time(value, task.times.get(&date).copied(), dialect))
        }
    }
    let suffix =
        task.field_layout.iter().map(|(_, s)| s.as_str()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
    let head = task.description.strip_suffix(&suffix);
    let description = head.unwrap_or(&task.description).trim_end();
    if !description.is_empty() {
        let _ = write!(text, " {description}");
    }
    if head.is_some() {
        for (name, fragment) in &task.field_layout {
            if let Some(i) = fields.iter().position(|(key, _)| key == name) {
                let _ = write!(text, " {}", fields.remove(i).1);
            }
            if !fragment.is_empty() {
                let _ = write!(text, " {fragment}");
            }
        }
    }
    for (_, raw) in fields {
        let _ = write!(text, " {raw}");
    }
    if let Some(id) = &task.block_id {
        let _ = write!(text, " ^{id}");
    }
    text
}

pub fn display_description(task: &TaskLine, filter: &str) -> String {
    task.description.replace(filter, "").trim().to_owned()
}

pub fn create(description: &str, filter: &str, today: NaiveDate, settings: &Settings) -> TaskLine {
    let mut description = description.lines().map(str::trim).collect::<Vec<_>>().join(" ");
    if !description.contains(filter) {
        description = format!("{filter} {description}")
    }
    let mut task =
        TaskLine { marker: "- ".into(), status: ' ', description: description.trim().into(), ..Default::default() };
    settings.stamp(&mut task, Created, today);
    task
}

/// Returns the inferred day separately: displaying a note must not persist a date into it.
pub fn inferred_schedule(task: &TaskLine, path: &VaultPath, folders: &str, extra_format: &str) -> Option<NaiveDate> {
    if task.start.or(task.scheduled).or(task.due).is_some() {
        return None;
    }
    if !folders.trim().is_empty()
        && !folders
            .split(',')
            .filter_map(|s| VaultPath::new(s.trim()))
            .any(|p| Path::new(path.as_str()).starts_with(p.as_str()))
    {
        return None;
    }
    let name = path.stem();
    for (i, _) in name.char_indices().filter(|(_, c)| c.is_ascii_digit()) {
        for (len, format) in [(10, "%Y-%m-%d"), (8, "%Y%m%d")] {
            if let Some(day) = name.get(i..i + len).and_then(|s| NaiveDate::parse_from_str(s, format).ok()) {
                return Some(day);
            }
        }
    }
    if extra_format == "YYYY-[W]ww" {
        return NaiveDate::parse_from_str(&format!("{name}-1"), "%G-W%V-%u").ok();
    }
    let format = if extra_format.contains('%') {
        extra_format.into()
    } else {
        let mut format = String::new();
        let mut rest = extra_format;
        while let Some(c) = rest.chars().next() {
            if let Some((token, fmt)) = [
                ("YYYY", "%Y"),
                ("YY", "%y"),
                ("dddd", "%A"),
                ("ddd", "%a"),
                ("MMMM", "%B"),
                ("MMM", "%b"),
                ("MM", "%m"),
                ("M", "%m"),
                ("DD", "%d"),
                ("Do", "%d"),
                ("D", "%d"),
            ]
            .into_iter()
            .find(|(t, _)| rest.starts_with(t))
            {
                format.push_str(fmt);
                rest = rest.strip_prefix(token)?;
            } else {
                format.push(c);
                rest = rest.strip_prefix(c)?;
            }
        }
        format
    };
    if extra_format.contains("Do") {
        for (i, c) in name.char_indices().filter(|(_, c)| c.is_ascii_digit()) {
            let rest = name.get(i + c.len_utf8()..)?;
            if rest.starts_with(['s', 'n', 'r', 't']) && matches!(rest.get(..2), Some("st" | "nd" | "rd" | "th")) {
                return NaiveDate::parse_from_str(&name.replacen(rest, rest.get(2..)?, 1), &format).ok();
            }
        }
    }
    NaiveDate::parse_from_str(name, &format).ok()
}

impl StatusType {
    pub fn is_open(self) -> bool {
        matches!(self, Self::Todo | Self::InProgress | Self::OnHold)
    }
    fn label(self) -> &'static str {
        match self {
            Self::Todo => "TODO",
            Self::InProgress => "IN_PROGRESS",
            Self::OnHold => "ON_HOLD",
            Self::Done => "DONE",
            Self::Cancelled => "CANCELLED",
            Self::NonTask => "NON_TASK",
        }
    }
}

impl StatusSet {
    pub fn get(&self, symbol: char) -> Option<&Status> {
        self.statuses.iter().find(|s| s.symbol == symbol)
    }
    pub fn kind(&self, symbol: char) -> StatusType {
        self.get(symbol).map_or(StatusType::Todo, |s| s.kind)
    }
    pub fn next(&self, symbol: char) -> char {
        self.get(symbol).map_or('x', |s| s.next)
    }

    pub fn configure(&mut self, status: Status) -> Result<(), String> {
        if status.name.trim().is_empty() || status.symbol.is_control() || status.next.is_control() {
            return Err("Invalid status symbol or name".into());
        }
        if let Some(old) = self.statuses.iter_mut().find(|s| s.symbol == status.symbol) {
            *old = status
        } else {
            self.statuses.push(status)
        }
        Ok(())
    }

    pub fn add_unknown(&mut self, symbols: impl IntoIterator<Item = char>) {
        for symbol in symbols {
            if !symbol.is_control() && self.get(symbol).is_none() {
                self.statuses.push(Status {
                    symbol,
                    name: format!("Unknown ({symbol})"),
                    next: 'x',
                    kind: StatusType::Todo,
                })
            }
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default()
    }

    fn successor(&self, done: char) -> char {
        let first = self.next(done);
        let mut current = first;
        let mut progress = None;
        let mut seen = HashSet::new();
        while seen.insert(current) {
            match self.kind(current) {
                StatusType::Todo => return current,
                StatusType::InProgress if current == first => return first,
                StatusType::InProgress => {
                    progress.get_or_insert(current);
                }
                _ => {}
            }
            current = self.next(current);
        }
        progress.unwrap_or(' ')
    }

    /// Symbol and name rows from Tasks' Reference/Status Collections. The two pairs of themes share tables.
    pub fn collection(name: &str) -> Option<Self> {
        let rows = match name {
            "AnuPpuccin" => {
                " Unchecked;xChecked;>Rescheduled;<Scheduled;!Important;-Cancelled;/In Progress;?Question;*Star;nNote;lLocation;iInformation;IIdea;SAmount;pPro;cCon;bBookmark;\"Quote;0Speech bubble 0;1Speech bubble 1;2Speech bubble 2;3Speech bubble 3;4Speech bubble 4;5Speech bubble 5;6Speech bubble 6;7Speech bubble 7;8Speech bubble 8;9Speech bubble 9"
            }
            "Aura" => {
                " incomplete;xcomplete / done;-cancelled;>deferred;/in progress, or half-done;!Important;?question;Rreview;+Inbox / task that should be processed later;bbookmark;Bbrainstorm;Ddeferred or scheduled;IInfo;iidea;Nnote;Qquote;Wwin / success / reward;Ppro;Ccon"
            }
            "Border" => {
                " To Do;/In Progress;xDone;-Cancelled;>Rescheduled;<Scheduled;!Important;?Question;iInfomation;SAmount;*Star;bBookmark;“Quote;nNote;lLocation;IIdea;pPro;cCon;uUp;dDown"
            }
            "Ebullientworks" => " Unchecked;xChecked;-Cancelled;/In Progress;>Deferred;!Important;?Question;rReview",
            "ITS" | "SlRvb" => {
                " Unchecked;xRegular;XChecked;-Dropped;>Forward;<Migrated;DDate;?Question;/Half Done;+Add;RResearch;!Important;iIdea;BBrainstorm;PPro;CCon;QQuote;NNote;bBookmark;IInformation;pParaphrase;LLocation;EExample;AAnswer;rReward;cChoice;dDoing;TTime;@Character / Person;tTalk;OOutline / Plot;~Conflict;WWorld;fClue / Find;FForeshadow;HFavorite / Health;&Symbolism;sSecret"
            }
            "LYT Mode" => {
                " Unchecked;xChecked;>Rescheduled;<Scheduled;!Important;-Cancelled;/In Progress;?Question;*Star;nNote;lLocation;iInformation;IIdea;SAmount;pPro;cCon;bBookmark;fFire;kKey;wWin;uUp;dDown"
            }
            "Minimal" | "Things" => {
                " to-do;/incomplete;xdone;-canceled;>forwarded;<scheduling;?question;!important;*star;\"quote;llocation;bbookmark;iinformation;Ssavings;Iidea;ppros;ccons;ffire;kkey;wwin;uup;ddown"
            }
            _ => return None,
        };
        let statuses = rows
            .split(';')
            .filter_map(|row| {
                let mut chars = row.chars();
                let symbol = chars.next()?;
                let name = chars.as_str();
                let (next, kind) = match symbol {
                    'x' | 'X' => (' ', StatusType::Done),
                    '-' => (' ', StatusType::Cancelled),
                    '/' => ('x', StatusType::InProgress),
                    'd' if name == "Doing" => ('x', StatusType::InProgress),
                    '0'..='9' => (symbol, StatusType::NonTask),
                    _ => ('x', StatusType::Todo),
                };
                Some(Status { symbol, name: name.into(), next, kind })
            })
            .collect();
        Some(Self { statuses })
    }

    pub fn report(&self, at: NaiveDateTime, filter: &str) -> String {
        let mut text = format!(
            "# Check your Statuses — {at}\n\n## Status Settings\n\n| Symbol | Name | Next | Type |\n|---|---|---|---|\n"
        );
        for s in &self.statuses {
            let _ = writeln!(
                text,
                "| `[{}]` | {} | `[{}]` | {} |",
                s.symbol,
                s.name.replace('|', "\\|"),
                s.next,
                s.kind.label()
            );
        }
        text.push_str("\n## Loaded Settings\n\n```mermaid\nflowchart LR\n");
        for s in &self.statuses {
            let _ =
                writeln!(text, "s{}[\"{}\"] --> s{}", s.symbol as u32, s.name.replace('"', "&quot;"), s.next as u32);
        }
        text.push_str("```\n\n## Sample Tasks\n\n");
        for s in &self.statuses {
            let _ = writeln!(text, "- [{}] {filter} {}", s.symbol, s.name);
        }
        text.push_str(
            "\n## Search the Sample Tasks\n\n```tasks\npath includes {{query.file.path}}\ngroup by status.type\n```\n",
        );
        text
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub stamp_time: bool,
    pub stamp_created: bool,
    pub stamp_done: bool,
    pub stamp_cancelled: bool,
    pub successor_below: bool,
    pub remove_scheduled: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            stamp_time: false,
            stamp_created: false,
            stamp_done: true,
            stamp_cancelled: true,
            successor_below: false,
            remove_scheduled: false,
        }
    }
}

impl Settings {
    pub fn stamp(&self, task: &mut TaskLine, field: DateField, today: NaiveDate) {
        let enabled = match field {
            Created => self.stamp_created,
            Done => self.stamp_done,
            Cancelled => self.stamp_cancelled,
            _ => false,
        };
        field.set(task, enabled.then_some(today));
        task.times.remove(&field);
        if enabled
            && self.stamp_time
            && let Some(time) = Local::now().time().with_second(0).and_then(|t| t.with_nanosecond(0))
        {
            task.times.insert(field, time);
        }
    }
}

fn invalid_date(raw: &str) -> Option<DateField> {
    let (key, value) = inline(raw).or_else(|| emoji(raw))?;
    let value = unlinked(split_time(value).0);
    if value.len() == 10 && value.parse::<NaiveDate>().is_ok() {
        return None;
    }
    date_field(key)
}

fn successor(task: &TaskLine, statuses: &StatusSet, today: NaiveDate, settings: &Settings) -> Option<TaskLine> {
    let rule = Rule::parse(task.recurrence.as_deref()?).ok()?;
    let order = if settings.remove_scheduled { [Due, Start, Scheduled] } else { [Due, Scheduled, Start] };
    let field = order
        .into_iter()
        .find(|f| f.get(task).is_some() || task.unknown.iter().any(|raw| invalid_date(raw) == Some(*f)))?;
    let anchor = field.get(task)?;
    let delta = rule.next(if rule.when_done { today } else { anchor })?.signed_duration_since(anchor);
    let mut next = task.clone();
    for f in order {
        if let Some(date) = f.get(task) {
            f.set(&mut next, Some(date.checked_add_signed(delta)?))
        }
    }
    if settings.remove_scheduled && field != Scheduled {
        Scheduled.set(&mut next, None)
    }
    settings.stamp(&mut next, Created, today);
    Done.set(&mut next, None);
    Cancelled.set(&mut next, None);
    next.id = None;
    next.block_id = None;
    next.depends_on.clear();
    next.status = statuses.successor(task.status);
    Some(next)
}

pub fn toggle(task: &TaskLine, statuses: &StatusSet, today: NaiveDate, settings: &Settings) -> Vec<TaskLine> {
    set_status(task, statuses.next(task.status), statuses, today, settings)
}

pub fn set_status(
    task: &TaskLine,
    symbol: char,
    statuses: &StatusSet,
    today: NaiveDate,
    settings: &Settings,
) -> Vec<TaskLine> {
    let old = statuses.kind(task.status);
    let new = statuses.kind(symbol);
    let mut changed = task.clone();
    changed.status = symbol;
    if old == new || old == StatusType::NonTask || new == StatusType::NonTask {
        return vec![changed];
    }
    if old == StatusType::Done {
        Done.set(&mut changed, None)
    }
    if old == StatusType::Cancelled {
        Cancelled.set(&mut changed, None)
    }
    if new == StatusType::Cancelled && settings.stamp_cancelled {
        settings.stamp(&mut changed, Cancelled, today)
    }
    if new != StatusType::Done {
        return vec![changed];
    }
    if settings.stamp_done {
        settings.stamp(&mut changed, Done, today)
    }
    let mut lines: Vec<_> = successor(&changed, statuses, today, settings).into_iter().collect();
    if task.on_completion.as_deref() != Some("delete") {
        lines.push(changed)
    }
    if settings.successor_below {
        lines.reverse()
    }
    lines
}

pub fn set_priority(task: &TaskLine, priority: Priority) -> TaskLine {
    TaskLine { priority, ..task.clone() }
}
pub fn priority_up(task: &TaskLine) -> TaskLine {
    set_priority(task, PRIORITIES.iter().rev().find(|p| p.0 < task.priority).map_or(task.priority, |p| p.0))
}
pub fn priority_down(task: &TaskLine) -> TaskLine {
    set_priority(task, PRIORITIES.iter().find(|p| p.0 > task.priority).map_or(task.priority, |p| p.0))
}

#[derive(Clone, Copy, Debug)]
pub enum DateCommand {
    Set(NaiveDate),
    Add(NaiveDate),
    Shift(i32),
    Remove,
}

pub fn change_date(task: &TaskLine, field: DateField, command: DateCommand, statuses: &StatusSet) -> TaskLine {
    let mut changed = task.clone();
    if (field == Done && statuses.kind(task.status) != StatusType::Done)
        || (field == Cancelled && statuses.kind(task.status) != StatusType::Cancelled)
    {
        return changed;
    }
    let current = field.get(task);
    let day = match command {
        DateCommand::Set(day) => Some(day),
        DateCommand::Add(day) => current.or(Some(day)),
        DateCommand::Shift(days) => {
            current.and_then(|d| d.checked_add_signed(TimeDelta::days(days.into()))).or(current)
        }
        DateCommand::Remove => None,
    };
    field.set(&mut changed, day);
    changed
}

#[derive(Clone, Copy, Debug, Default)]
pub enum Postpone {
    #[default]
    DueFirst,
    ScheduledFirst,
    StartFirst,
    Only(DateField),
}

pub fn postpone_target(
    task: &TaskLine,
    statuses: &StatusSet,
    today: NaiveDate,
    mode: Postpone,
) -> Option<(DateField, NaiveDate)> {
    if !statuses.kind(task.status).is_open() || task.unknown.iter().any(|s| invalid_date(s).is_some()) {
        return None;
    }
    let fields: &[_] = match mode {
        Postpone::DueFirst => &[Due, Scheduled, Start],
        Postpone::ScheduledFirst => &[Scheduled, Due, Start],
        Postpone::StartFirst => &[Start, Scheduled, Due],
        Postpone::Only(ref f @ (Due | Scheduled | Start)) => std::slice::from_ref(f),
        Postpone::Only(_) => return None,
    };
    let field = fields.iter().find(|f| f.get(task).is_some())?;
    Some((*field, field.get(task)?.max(today).succ_opt()?))
}

pub fn postpone(task: &TaskLine, statuses: &StatusSet, today: NaiveDate, mode: Postpone) -> Option<TaskLine> {
    let (field, date) = postpone_target(task, statuses, today, mode)?;
    Some(change_date(task, field, DateCommand::Set(date), statuses))
}

/// The caller supplies the vault snapshot, not only the current query results.
pub fn fresh_id(tasks: &[TaskLine]) -> String {
    let used: HashSet<_> = tasks.iter().flat_map(|t| t.id.iter().chain(&t.depends_on)).collect();
    let mut n = 1;
    loop {
        let id = format!("t{n:05}");
        if !used.contains(&id) {
            return id;
        }
        n += 1usize;
    }
}

pub fn blocks(before: &TaskLine, after: &TaskLine, statuses: &StatusSet) -> bool {
    statuses.kind(before.status).is_open()
        && statuses.kind(after.status).is_open()
        && before.id.as_ref().is_some_and(|id| after.depends_on.contains(id))
}

/// Plan a pair of line replacements together. Reject cycles before allocating an ID.
pub fn dependency(tasks: &[TaskLine], before: usize, after: usize, add: bool) -> Result<(TaskLine, TaskLine), String> {
    let mut first = tasks.get(before).ok_or("Missing prerequisite")?.clone();
    let mut second = tasks.get(after).ok_or("Missing dependent")?.clone();
    if before == after {
        return Err("A task cannot depend on itself".into());
    }
    if !add {
        second.depends_on.retain(|id| Some(id) != first.id.as_ref());
        return Ok((first, second));
    }
    let mut pending: Vec<_> = first.depends_on.iter().collect();
    let mut seen = HashSet::new();
    while let Some(id) = pending.pop() {
        if Some(id) == second.id.as_ref() {
            return Err("Dependency cycle".into());
        }
        if seen.insert(id)
            && let Some(parent) = tasks.iter().find(|t| t.id.as_ref() == Some(id))
        {
            pending.extend(&parent.depends_on)
        }
    }
    let id = first.id.get_or_insert_with(|| fresh_id(tasks));
    if !valid_id(id) || tasks.iter().enumerate().any(|(i, t)| i != before && t.id.as_ref() == Some(id)) {
        return Err("Invalid or duplicate task ID".into());
    }
    if !second.depends_on.contains(id) {
        second.depends_on.push(id.clone())
    }
    Ok((first, second))
}

/// Source order is proximity order, supplied by the editor (same file first).
pub fn dependency_matches<'a>(tasks: impl IntoIterator<Item = &'a TaskLine>, text: &str) -> Vec<&'a TaskLine> {
    let query = text.to_lowercase();
    tasks
        .into_iter()
        .filter(|t| {
            let description = t.description.to_lowercase();
            query.split_whitespace().all(|word| description.contains(word))
        })
        .take(20)
        .collect()
}

/// Complete the value following a field sign or Dataview key. Tasks are in proximity order.
pub fn value_suggestions(
    key: &str,
    input: &str,
    today: NaiveDate,
    tasks: &[TaskLine],
    statuses: &StatusSet,
    max: usize,
) -> Vec<String> {
    let query = input.to_lowercase();
    let mut values = vec![];
    if date_field(key).is_some() {
        if let Some(date) = crate::dates::parse_day(input, today) {
            values.push(date.to_string())
        } else {
            for word in ["today", "tomorrow", "yesterday"] {
                if word.contains(&query)
                    && let Some(day) = crate::dates::parse_day(word, today)
                {
                    values.push(day.to_string())
                }
            }
        }
    } else {
        match key {
            "🔁" | "repeat" => {
                if Rule::parse(input).is_ok() {
                    values.push(input.into())
                } else {
                    values.extend(
                        [
                            "every day",
                            "every weekday",
                            "every week",
                            "every month",
                            "every year",
                            "every week when done",
                        ]
                        .into_iter()
                        .filter(|s| s.contains(&query))
                        .map(String::from),
                    )
                }
            }
            "🆔" | "id" => values.push(fresh_id(tasks)),
            "⛔" | "dependsOn" => {
                let (prefix, term) = input.rsplit_once(',').unwrap_or(("", input));
                let candidates = tasks.iter().filter(|t| {
                    statuses.kind(t.status).is_open()
                        && t.id.as_ref().is_some_and(|id| !prefix.split(',').any(|other| other.trim() == id))
                });
                for id in dependency_matches(candidates, term).iter().filter_map(|t| t.id.as_ref()) {
                    values.push(if prefix.is_empty() { id.clone() } else { format!("{prefix},{id}") })
                }
            }
            _ => {}
        }
    }
    values.truncate(max);
    values
}

/// Field completions for the current token. The editor owns cursor/bracket handling and the newline item.
pub fn suggestions(task: &TaskLine, dialect: Dialect, token: &str, min: usize, max: usize) -> Vec<String> {
    if token.chars().count() < min {
        return Vec::new();
    }
    let query = token.to_ascii_lowercase();
    let mut results = vec![];
    let mut offer = |sign: &str, name: &str, description: &str| {
        if results.len() < max && format!("{name} {description}").to_ascii_lowercase().contains(&query) {
            results.push(match dialect {
                Dialect::Emoji => sign.into(),
                Dialect::Dataview if name == "priority" => format!("priority:: {description}"),
                Dialect::Dataview => format!("{name}:: "),
            })
        }
    };
    for (field, sign, name) in DATES {
        if field.get(task).is_none() {
            offer(sign, name, if field == Done { "done date" } else { "date" })
        }
    }
    if task.recurrence.is_none() {
        offer("🔁", "repeat", "recurrence every")
    }
    if task.id.is_none() {
        offer("🆔", "id", "")
    }
    if task.depends_on.is_empty() {
        offer("⛔", "dependsOn", "depends on id")
    }
    if task.on_completion.is_none() {
        offer("🏁", "onCompletion", "keep delete")
    }
    if task.priority == Priority::Normal {
        for (priority, sign, name) in PRIORITIES {
            if priority != Priority::Normal {
                offer(sign, "priority", name)
            }
        }
    }
    results
}
