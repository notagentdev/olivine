//! Read-only calendar subscriptions and deterministic iCalendar exports.
use crate::{
    TaskNote,
    notes::Choice,
    rrule::{Rule, datetime},
    time::duration,
};
use chrono::{DateTime, Days, Months, NaiveDate, NaiveDateTime, TimeDelta, TimeZone, Utc};
use chrono_tz::Tz;
use olivin_core::VaultPath;
use serde_json::json;
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    File(VaultPath),
    Url { url: String, username: Option<String> },
}
impl Source {
    pub fn url(url: &str, username: Option<String>) -> Option<Self> {
        if !(url.starts_with("https://") || username.is_none() && url.starts_with("http://")) {
            return None;
        }
        Some(Self::Url { url: url.into(), username })
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub uid: String,
    pub instance: Option<DateTime<Utc>>,
    pub title: String,
    pub description: String,
    pub location: String,
    pub url: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub all_day: bool,
}
impl Event {
    pub fn id(&self, series: bool) -> String {
        if !series && let Some(id) = self.instance {
            return format!("{}#{}", self.uid, id.to_rfc3339());
        }
        self.uid.clone()
    }
    pub fn link(&self, t: &mut TaskNote, series: bool) {
        let ids = t.extra.entry("icsEventId").or_insert_with(|| json!([]));
        if ids.is_string() {
            *ids = json!([ids]);
        }
        if let Some(ids) = ids.as_array_mut() {
            let v = json!(self.id(series));
            if !ids.contains(&v) {
                ids.push(v)
            }
            if !t.tags.iter().any(|v| v == "ics_event") {
                t.tags.push("ics_event".into())
            }
        }
    }
    pub fn task(&self, zone: Tz, series: bool) -> TaskNote {
        let scheduled =
            self.start.with_timezone(&zone).format(if self.all_day { "%F" } else { "%FT%H:%M" }).to_string();
        let mut t = TaskNote {
            title: self.title.clone(),
            scheduled: Some(scheduled),
            time_estimate: u32::try_from((self.end - self.start).num_minutes()).ok(),
            ..Default::default()
        };
        if !self.location.is_empty() {
            t.contexts.push(self.location.clone())
        }
        self.link(&mut t, series);
        t
    }
    pub fn variables(&self, subscription: &str) -> BTreeMap<String, String> {
        [
            ("Title", self.title.clone()),
            ("Description", self.description.clone()),
            ("Location", self.location.clone()),
            ("Url", self.url.clone()),
            ("Subscription", subscription.into()),
            ("Id", self.uid.clone()),
            ("Start", self.start.to_rfc3339()),
            ("End", self.end.to_rfc3339()),
        ]
        .into_iter()
        .map(|(key, v)| (format!("icsEvent{key}"), v))
        .collect()
    }
}
pub(crate) fn unescape(s: &str) -> String {
    let mut chars = s.chars();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(other) => out.push(other),
                None => out.push(c),
            }
        } else {
            out.push(c)
        }
    }
    out
}
#[derive(Default)]
pub(crate) struct Component(Vec<(String, String)>);
impl Component {
    pub(crate) fn fields<'a>(&'a self, key: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
        self.0
            .iter()
            .filter(move |(k, _)| k.split(';').next().is_some_and(|s| s.eq_ignore_ascii_case(key)))
            .map(|(k, v)| (k.as_str(), v.as_str()))
    }
    pub(crate) fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(k, _)| k.split(';').next().is_some_and(|s| s.eq_ignore_ascii_case(key)))
            .map(|(_, v)| v.as_str())
    }
    fn date(&self, key: &str, zone: Tz) -> Option<(NaiveDateTime, Tz, bool)> {
        let (k, v) = self.fields(key).next()?;
        let tz = event_zone(k, v, zone);
        Some((datetime(v)?, tz, !v.contains('T')))
    }
    fn declined(&self, owner: &str) -> Option<bool> {
        if !owner.contains('@') {
            return None;
        }
        self.fields("ATTENDEE").find_map(|(k, v)| {
            v.rsplit(':')
                .next()?
                .eq_ignore_ascii_case(owner)
                .then(|| k.to_ascii_uppercase().split(';').any(|p| p == "PARTSTAT=DECLINED"))
        })
    }
    fn cancelled(&self) -> bool {
        self.get("STATUS").is_some_and(|s| s.eq_ignore_ascii_case("CANCELLED"))
    }
    fn length(&self, start: DateTime<Utc>, zone: Tz) -> Option<TimeDelta> {
        if let Some((dt, tz, _)) = self.date("DTEND", zone) {
            return Some(instant(dt, tz)? - start);
        }
        self.get("DURATION").and_then(duration)
    }
}
fn event_zone(k: &str, v: &str, fallback: Tz) -> Tz {
    if v.ends_with('Z') {
        chrono_tz::UTC
    } else {
        k.split(';').find_map(|p| p.strip_prefix("TZID=")?.trim_matches('"').parse().ok()).unwrap_or(fallback)
    }
}
// Rule arithmetic uses the series wall clock, including for UTC exclusions and UNTIL.
pub(crate) fn local_date(key: &str, value: &str, zone: Tz) -> Option<String> {
    if !value.contains('T') {
        return Some(value.into());
    }
    let at = instant(datetime(value)?, event_zone(key, value, zone))?;
    Some(at.with_timezone(&zone).format("%Y%m%dT%H%M%S").to_string())
}
fn instant(dt: NaiveDateTime, zone: Tz) -> Option<DateTime<Utc>> {
    zone.from_local_datetime(&dt).earliest().map(|v| v.to_utc())
}
pub(crate) fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        if let Some(tail) = line.strip_prefix([' ', '\t'])
            && let Some(last) = lines.last_mut()
        {
            last.push_str(tail)
        } else {
            lines.push(line.into())
        }
    }
    lines
}
pub(crate) fn components(text: &str, kind: &str) -> (String, Vec<Component>) {
    let mut owner = String::new();
    let mut events = Vec::new();
    let mut current = None;
    let mut alarm = false;
    for line in unfold(text) {
        let Some((k, v)) = line.split_once(':') else { continue };
        match (k, v) {
            ("X-WR-CALNAME", _) => owner = v.trim().into(),
            ("BEGIN", v) if v == kind => current = Some(Component::default()),
            ("END", v) if v == kind => {
                if let Some(e) = current.take() {
                    events.push(e)
                }
            }
            ("BEGIN", "VALARM") => alarm = true,
            ("END", "VALARM") => alarm = false,
            _ if !alarm => {
                if let Some(e) = current.as_mut() {
                    e.0.push((k.into(), v.into()))
                }
            }
            _ => {}
        }
    }
    (owner, events)
}
/// Expand each series from thirty days before today through one calendar year ahead.
pub fn parse(text: &str, today: NaiveDate, zone: Tz) -> Vec<Event> {
    let (owner, components) = components(text, "VEVENT");
    let mut out = Vec::new();
    let first = today.checked_sub_days(Days::new(30)).unwrap_or(today);
    let last = today.checked_add_months(Months::new(12)).unwrap_or(today);
    let mut exceptions = HashMap::new();
    for c in &components {
        if let (Some(uid), Some((dt, tz, _))) = (c.get("UID"), c.date("RECURRENCE-ID", zone))
            && let Some(id) = instant(dt, tz)
        {
            exceptions.insert((uid, id), c);
        }
    }
    for c in components.iter().filter(|c| !c.cancelled() && c.get("RECURRENCE-ID").is_none()) {
        let (Some(uid), Some((start, tz, all_day))) = (c.get("UID"), c.date("DTSTART", zone)) else { continue };
        let Some(base) = instant(start, tz) else { continue };
        let length = if all_day {
            c.date("DTEND", tz)
                .map(|(end, _, _)| end - start)
                .or_else(|| c.get("DURATION").and_then(duration))
                .unwrap_or(TimeDelta::days(1))
        } else {
            c.length(base, tz).unwrap_or_default()
        };
        let recurring = c.get("RRULE").is_some() || c.get("RDATE").is_some();
        let dates = if recurring {
            let mut rule = format!("DTSTART:{}", start.format("%Y%m%dT%H%M%S"));
            for name in ["RRULE", "RDATE", "EXDATE"] {
                for (key, v) in c.fields(name) {
                    let value = if name == "RRULE" {
                        v.split(';')
                            .map(|part| {
                                part.strip_prefix("UNTIL=")
                                    .and_then(|date| local_date(key, date, tz))
                                    .map_or_else(|| part.to_owned(), |date| format!("UNTIL={date}"))
                            })
                            .collect::<Vec<_>>()
                            .join(";")
                    } else {
                        v.split(',').filter_map(|date| local_date(key, date, tz)).collect::<Vec<_>>().join(",")
                    };
                    if !value.is_empty() {
                        rule += &format!("\n{name}:{value}")
                    }
                }
            }
            let Ok(rule) = Rule::parse(&rule, None) else { continue };
            rule.between(first, last).collect::<Vec<_>>()
        } else {
            vec![start]
        };
        for dt in dates {
            let Some(id) = instant(dt, tz) else { continue };
            let exception = exceptions.get(&(uid, id)).copied();
            if exception.is_some_and(Component::cancelled)
                || exception.and_then(|e| e.declined(&owner)).or_else(|| c.declined(&owner)).unwrap_or(false)
            {
                continue;
            }
            let (changed, changed_zone, all_day) =
                exception.and_then(|e| e.date("DTSTART", tz)).unwrap_or((dt, tz, all_day));
            let Some(at) = instant(changed, changed_zone) else { continue };
            let length = exception.and_then(|e| e.length(at, changed_zone)).unwrap_or(length);
            let end = if all_day {
                changed.checked_add_signed(length).and_then(|d| instant(d, changed_zone))
            } else {
                at.checked_add_signed(length)
            };
            let Some(end) = end else { continue };
            let field = |k| unescape(exception.and_then(|e| e.get(k)).or_else(|| c.get(k)).unwrap_or_default());
            out.push(Event {
                uid: unescape(uid),
                instance: recurring.then_some(id),
                start: at,
                end,
                all_day,
                title: field("SUMMARY"),
                description: field("DESCRIPTION"),
                url: field("URL"),
                location: field("LOCATION"),
            });
        }
    }
    out.sort_by_key(|e| e.start);
    out
}
#[derive(Default, Debug)]
pub struct Export {
    pub exclude_archived: bool,
    pub exclude_completed: bool,
    pub require_due: bool,
    pub require_scheduled: bool,
    pub path: Option<VaultPath>,
    pub interval_minutes: Option<u32>,
}
impl Export {
    pub fn next(&self, last: DateTime<Utc>) -> Option<DateTime<Utc>> {
        self.path.as_ref()?;
        last.checked_add_signed(TimeDelta::minutes(i64::from(self.interval_minutes.filter(|n| *n > 0)?)))
    }
}
pub(crate) fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\r', "").replace('\n', "\\n").replace(';', "\\;").replace(',', "\\,")
}
pub(crate) fn line(out: &mut String, s: &str) {
    let mut bytes = 0;
    for c in s.chars() {
        if bytes + c.len_utf8() > 75 {
            out.push_str("\r\n ");
            bytes = 1
        }
        out.push(c);
        bytes += c.len_utf8()
    }
    out.push_str("\r\n")
}
pub fn export<'a>(
    tasks: impl IntoIterator<Item = (&'a str, &'a TaskNote)>,
    settings: &Export,
    statuses: &[Choice],
    now: DateTime<Utc>,
) -> String {
    let mut out = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Olivine//Tasks//EN\r\n");
    for (uid, t) in tasks {
        if settings.exclude_archived && t.archived
            || settings.exclude_completed && statuses.iter().any(|s| s.completed && s.value == t.status)
            || settings.require_due && t.due.is_none()
            || settings.require_scheduled && t.scheduled.is_none()
        {
            continue;
        }
        let Some(raw) = t.scheduled.as_deref().or(t.due.as_deref()) else { continue };
        let Some(start) = datetime(raw) else { continue };
        let timed = t.scheduled.is_some() && raw.contains('T');
        let due = t.due.as_deref().and_then(datetime).filter(|dt| *dt > start);
        let end = if timed {
            due.or_else(|| {
                start
                    .checked_add_signed(TimeDelta::minutes(i64::from(t.time_estimate.filter(|n| *n > 0).unwrap_or(60))))
            })
        } else {
            due.unwrap_or(start).checked_add_days(Days::new(1))
        };
        let Some(end) = end else { continue };
        line(&mut out, "BEGIN:VEVENT");
        line(&mut out, &format!("UID:{}", escape(uid)));
        line(&mut out, &now.format("DTSTAMP:%Y%m%dT%H%M%SZ").to_string());
        line(&mut out, &format!("SUMMARY:{}", escape(&t.title)));
        for (key, dt) in [("DTSTART", start), ("DTEND", end)] {
            line(&mut out, &format!("{key}{}", dt.format(if timed { ":%Y%m%dT%H%M%S" } else { ";VALUE=DATE:%Y%m%d" })))
        }
        line(&mut out, "END:VEVENT");
    }
    line(&mut out, "END:VCALENDAR");
    out
}
