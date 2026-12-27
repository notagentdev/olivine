//! First-line TaskNotes capture. Spans are byte ranges into the unmodified first line.
use crate::{TaskNote, dates::parse_day};
use chrono::{Datelike, Days, NaiveDate, NaiveTime, Timelike};
use regex::Regex;
use std::{
    collections::{BTreeMap, HashSet},
    ops::Range,
    sync::OnceLock,
};

#[derive(Clone, Debug)]
pub struct CaptureSettings {
    /// Field to selector; an empty selector disables it. Custom fields are accepted here too.
    pub triggers: BTreeMap<String, String>,
    pub field_types: BTreeMap<String, crate::notes::FieldKind>,
    pub statuses: Vec<String>,
    pub priorities: Vec<String>,
    pub default_scheduled: bool,
    pub manual: HashSet<String>,
    pub released: Vec<Range<usize>>,
}
impl Default for CaptureSettings {
    fn default() -> Self {
        Self {
            triggers: [("tag", "#"), ("context", "@"), ("project", "+"), ("status", "*"), ("priority", "!")]
                .into_iter()
                .map(|(k, v)| (k.into(), v.into()))
                .collect(),
            field_types: BTreeMap::new(),
            statuses: crate::notes::statuses().into_iter().map(|v| v.value).collect(),
            priorities: crate::notes::priorities().into_iter().map(|v| v.value).collect(),
            default_scheduled: false,
            manual: HashSet::new(),
            released: Vec::new(),
        }
    }
}
#[derive(Debug, Default, PartialEq)]
pub struct Captured {
    pub task: TaskNote,
    pub details: String,
    pub spans: Vec<(Range<usize>, String)>,
}

fn weekday(s: &str) -> Option<(u32, &'static str)> {
    Some(match s {
        "monday" | "mon" | "montag" => (0, "MO"),
        "tuesday" | "tue" | "dienstag" => (1, "TU"),
        "wednesday" | "wed" | "mittwoch" => (2, "WE"),
        "thursday" | "thu" | "donnerstag" => (3, "TH"),
        "friday" | "fri" | "freitag" => (4, "FR"),
        "saturday" | "sat" | "samstag" => (5, "SA"),
        "sunday" | "sun" | "sonntag" => (6, "SU"),
        _ => return None,
    })
}
fn day(s: &str, today: NaiveDate) -> Option<NaiveDate> {
    let word = match s {
        "heute" => "today",
        "morgen" => "tomorrow",
        "gestern" => "yesterday",
        "übermorgen" | "day after tomorrow" => return today.checked_add_days(Days::new(2)),
        "next week" | "nächste woche" => return today.checked_add_days(Days::new(7)),
        "next month" | "nächsten monat" => return today.checked_add_months(chrono::Months::new(1)),
        "weekend" | "wochenende" => "saturday",
        _ => s,
    };
    if let Some((n, _)) = weekday(word.split_whitespace().last()?)
        && (word.split_whitespace().count() == 1 || word.starts_with("next ") || word.starts_with("nächsten "))
    {
        let delta = (n + 7 - today.weekday().num_days_from_monday()) % 7;
        return today.checked_add_days(Days::new(if delta == 0 { 7 } else { u64::from(delta) }));
    }
    if let Some((month, date)) = word.split_once(' ') {
        let date = date.trim_end_matches(char::is_alphabetic);
        let raw = format!("{month} {date} {}", today.year());
        if let Ok(d) = NaiveDate::parse_from_str(&raw, "%B %d %Y") {
            return if d < today { d.with_year(today.year() + 1) } else { Some(d) };
        }
    }
    parse_day(word, today).or_else(|| NaiveDate::parse_from_str(word, "%d.%m.%Y").ok())
}
fn clock(s: &str) -> Option<NaiveTime> {
    let s = s.trim_start_matches("at ").trim_start_matches("um ").trim_end_matches(" uhr");
    match s {
        "noon" | "mittag" => NaiveTime::from_hms_opt(12, 0, 0),
        "midnight" | "mitternacht" => Some(NaiveTime::MIN),
        _ => {
            let compact = s.replace(' ', "");
            let value = compact.trim_end_matches("am").trim_end_matches("pm");
            let (h, m) = value.split_once(':').unwrap_or((value, "0"));
            let mut hour = h.parse::<u32>().ok()?;
            if compact != value {
                if !(1..=12).contains(&hour) {
                    return None;
                }
                hour = hour % 12 + if compact.ends_with("pm") { 12 } else { 0 }
            }
            NaiveTime::from_hms_opt(hour, m.parse().ok()?, 0)
        }
    }
}
/// Whether a word that can be a day is more often an ordinary one ("we", "may", "sat"). Then only a word before it, such
/// as "due", makes it a day.
fn ordinary(word: &str, field: Option<&str>) -> bool {
    match word {
        "sat" | "sun" | "wed" => field.is_none(),
        "td" | "tm" | "yd" | "tw" | "nw" | "we" => matches!(field, None | Some("on" | "am")),
        _ => word.parse::<chrono::Month>().is_ok() && matches!(field, None | Some("on" | "am")),
    }
}
fn phrase(s: &str, today: NaiveDate, scheduled: bool) -> Option<(String, String, usize)> {
    static PATTERN: OnceLock<Option<Regex>> = OnceLock::new();
    let re=PATTERN.get_or_init(||Regex::new(concat!(r"(?ix)^(",
        r"(?P<repeat>(?:every|jeden|jede|jedes)\s+(?:\d+\s+)?\pL+|daily|weekly|monthly|yearly|täglich|wöchentlich|monatlich|jährlich)|",
        r"(?P<duration>\d+\s*(?:(?:hours?|hrs?|h|stunden?|std)(?:\s*\d+\s*(?:minutes?|mins?|m|minuten?))?|minutes?|mins?|m|minuten?))|",
        r"(?P<time>(?:(?:at|um)\s+)?(?:\d{1,2}:\d\d(?:\s*(?:am|pm|uhr))?|\d{1,2}\s*(?:am|pm|uhr)|noon|midnight|mittag|mitternacht))|",
        r"(?P<priority>high|normal|low)\s+priority|",
        r"(?:(?P<field>due|by|scheduled|on|fällig|bis|geplant|am|📅|⏳):?\s*)?",
        r"(?P<day>\d{4}-\d\d-\d\d|\d{1,2}\.\d{1,2}\.\d{4}|(?:january|february|march|april|may|june|july|august|september|october|november|december)\s+\d{1,2}(?:st|nd|rd|th)?|day\s+after\s+tomorrow|(?:next|nächsten|nächste)\s+\pL+|\pL+))\b"
    )).ok()).as_ref()?;
    let c = re.captures(s)?;
    let len = c.get(0)?.end();
    let get = |key| c.name(key).map(|v| v.as_str().to_lowercase());
    let (field, value) = if let Some(v) = get("repeat") {
        let mut words = v.split_whitespace();
        let unit = words.next_back()?;
        let mut rule = match unit {
            "daily" | "day" | "days" | "täglich" | "tag" | "tage" => "FREQ=DAILY".into(),
            "weekly" | "week" | "weeks" | "wöchentlich" | "woche" | "wochen" => "FREQ=WEEKLY".into(),
            "monthly" | "month" | "months" | "monatlich" | "monat" | "monate" => "FREQ=MONTHLY".into(),
            "yearly" | "year" | "years" | "jährlich" | "jahr" | "jahre" => "FREQ=YEARLY".into(),
            _ => format!("FREQ=WEEKLY;BYDAY={}", weekday(unit)?.1),
        };
        if let Some(n) = words.find_map(|w| w.parse::<u32>().ok()).filter(|n| *n > 0) {
            rule += &format!(";INTERVAL={n}")
        }
        ("recurrence", rule)
    } else if let Some(v) = get("duration") {
        let mut numbers = v.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty());
        let n = numbers.next()?.parse::<u32>().ok()?;
        let hours = matches!(v.chars().find(|c| c.is_alphabetic()), Some('h' | 's'));
        let extra = numbers.next().unwrap_or("0").parse::<u32>().ok()?;
        ("timeEstimate", n.checked_mul(if hours { 60 } else { 1 })?.checked_add(extra)?.to_string())
    } else if let Some(v) = get("time") {
        let time = clock(&v)?;
        ("time", format!("{:02}:{:02}", time.hour(), time.minute()))
    } else if let Some(v) = get("priority") {
        ("priority", v)
    } else {
        let field = match get("field").as_deref() {
            Some("scheduled" | "geplant" | "⏳") => "scheduled",
            Some("due" | "by" | "fällig" | "bis" | "📅") => "due",
            _ if scheduled => "scheduled",
            _ => "due",
        };
        let word = get("day")?;
        if ordinary(&word, get("field").as_deref()) {
            return None;
        }
        (field, day(&word, today)?.to_string())
    };
    Some((field.into(), value, len))
}
fn quoted(s: &str) -> Option<(&str, usize)> {
    if let Some((_, rest)) = s.strip_prefix('[').and_then(|tail| tail.split_once("]("))
        && let Some((_, suffix)) = rest.split_once(')')
    {
        let n = s.len() - suffix.len();
        return Some((s.get(..n)?, n));
    }
    for (open, close) in [("[[", "]]"), ("\"", "\""), ("'", "'"), ("`", "`")] {
        if let Some(tail) = s.strip_prefix(open)
            && let Some((content, _)) = tail.split_once(close)
        {
            let n = open.len() + content.len() + close.len();
            return Some((if open == "[[" { s.get(..n)? } else { content }, n));
        }
    }
    None
}
fn selector(s: &str, settings: &CaptureSettings) -> Option<(String, String, usize)> {
    let (key, tail) = settings
        .triggers
        .iter()
        .filter(|(_, v)| !v.is_empty() && v.chars().count() <= 10)
        .filter_map(|(k, v)| {
            s.strip_prefix(v).or_else(|| s.strip_prefix(k)?.strip_prefix(':')).map(|tail| (k, tail.trim_start()))
        })
        .min_by_key(|(_, tail)| tail.len())?;
    let (value, n) = quoted(tail).unwrap_or_else(|| {
        if tail.starts_with("https://") || tail.starts_with("http://") {
            let url = tail.split_whitespace().next().unwrap_or_default();
            return (url, url.len());
        }
        let end = tail.find(|c: char| !c.is_alphanumeric() && !"_-/".contains(c)).unwrap_or(tail.len());
        (tail.get(..end).unwrap_or_default(), end)
    });
    if value.is_empty() {
        return None;
    }
    let value = match key.as_str() {
        "status" => settings.statuses.iter().find(|v| v.eq_ignore_ascii_case(value))?.clone(),
        "priority" => settings.priorities.iter().find(|v| v.eq_ignore_ascii_case(value))?.clone(),
        _ => value.into(),
    };
    Some((key.clone(), value, s.len() - tail.len() + n))
}
pub fn parse(text: &str, settings: &CaptureSettings, today: NaiveDate) -> Captured {
    let (line, details) = text.split_once('\n').unwrap_or((text, ""));
    let mut out = Captured { details: details.into(), ..Default::default() };
    let mut title = Vec::new();
    let mut rest = line.trim_start();
    let mut last_date = if settings.default_scheduled { "scheduled" } else { "due" };
    let mut pending = None;
    while !rest.is_empty() {
        let start = line.len() - rest.len();
        let word = rest.split_whitespace().next().unwrap_or_default();
        let mut consumed = word.len();
        if let Some((literal, n)) = quoted(rest) {
            title.push(literal);
            consumed = n;
        } else if let Some(literal) = word.strip_prefix('\\') {
            title.push(literal)
        } else if let Some((key, value, n)) = selector(rest, settings)
            .or_else(|| phrase(rest, today, settings.default_scheduled))
            .filter(|(_, _, n)| !settings.released.iter().any(|r| r.start < start + n && r.end > start))
        {
            consumed = n;
            out.spans.push((start..start + n, key.clone()));
            if !settings.manual.contains(&key) {
                let t = &mut out.task;
                match key.as_str() {
                    "tag" => t.tags.push(value),
                    "project" => t.projects.push(value),
                    "context" => t.contexts.push(value),
                    "status" => t.status = value,
                    "priority" => t.priority = value,
                    "timeEstimate" => t.time_estimate = value.parse().ok(),
                    "recurrence" => t.recurrence = Some(value),
                    "due" | "scheduled" => {
                        last_date = if key == "due" { "due" } else { "scheduled" };
                        let slot = if key == "due" { &mut t.due } else { &mut t.scheduled };
                        *slot = Some(if let Some(time) = pending.take() { format!("{value}T{time}") } else { value });
                    }
                    "time" => {
                        let slot = if last_date == "due" { &mut t.due } else { &mut t.scheduled };
                        if let Some(d) = slot {
                            if let Some((date, _)) = d.split_once('T') {
                                d.truncate(date.len());
                            }
                            d.push('T');
                            d.push_str(&value)
                        } else {
                            pending = Some(value)
                        }
                    }
                    _ => {
                        let parsed = settings.field_types.get(&key).and_then(|kind| kind.parse(&value));
                        t.extra.insert(key, parsed.unwrap_or_else(|| value.into()));
                    }
                }
            }
        } else {
            title.push(word)
        }
        let tail = rest.get(consumed..).unwrap_or_default();
        let suffix =
            tail.split_whitespace().next().filter(|_| !tail.starts_with(char::is_whitespace)).unwrap_or_default();
        if !suffix.is_empty() {
            title.push(suffix)
        }
        rest = tail.get(suffix.len()..).unwrap_or_default().trim_start();
    }
    if let Some(time) = pending
        && !settings.manual.contains(last_date)
    {
        let slot = if last_date == "due" { &mut out.task.due } else { &mut out.task.scheduled };
        *slot = Some(format!("{today}T{time}"))
    }
    out.task.title = title.join(" ");
    out
}
#[derive(Clone, Default, Debug)]
pub struct Suggestion {
    pub value: String,
    pub label: String,
    pub tokens: Vec<String>,
}
pub fn suggest<'a>(items: &'a [Suggestion], needle: &str) -> Vec<&'a Suggestion> {
    let needle = needle.to_lowercase();
    items
        .iter()
        .filter(|i| [&i.value, &i.label].into_iter().chain(&i.tokens).any(|s| s.to_lowercase().contains(&needle)))
        .take(20)
        .collect()
}
