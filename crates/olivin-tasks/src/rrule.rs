//! TaskNotes recurrence identities are calendar days, separate from the next placement.
use crate::{
    TaskNote,
    notes::{Choice, next_status},
};
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use rrule::RRuleSet;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(crate) fn datetime(s: &str) -> Option<NaiveDateTime> {
    let s = s.trim_end_matches('Z');
    ["%Y-%m-%dT%H:%M", "%Y-%m-%dT%H:%M:%S", "%Y%m%dT%H%M%S", "%Y%m%dT%H%M"]
        .iter()
        .find_map(|f| NaiveDateTime::parse_from_str(s, f).ok())
        .or_else(|| {
            ["%F", "%Y%m%d"]
                .iter()
                .find_map(|f| NaiveDate::parse_from_str(s, f).ok().map(|d| d.and_time(NaiveTime::MIN)))
        })
}
fn format(dt: NaiveDateTime, timed: bool) -> String {
    dt.format(if timed { "%FT%H:%M" } else { "%F" }).to_string()
}
fn parts(text: &str) -> Vec<String> {
    text.trim()
        .replace(";FREQ=", "\nRRULE:FREQ=")
        .replace(";RRULE:", "\nRRULE:")
        .replace(";EXDATE:", "\nEXDATE:")
        .replace(";RDATE:", "\nRDATE:")
        .lines()
        .map(|s| s.trim().to_owned())
        .collect()
}
#[derive(Clone, Debug)]
pub struct Rule {
    set: RRuleSet,
    pub start: NaiveDateTime,
    pub timed: bool,
}
impl Rule {
    pub fn parse(text: &str, scheduled: Option<&str>) -> Result<Self, String> {
        let lines = parts(text);
        let raw = lines
            .iter()
            .find(|l| l.starts_with("DTSTART"))
            .and_then(|l| l.split_once(':'))
            .map(|(_, v)| v)
            .or(scheduled)
            .ok_or("Missing DTSTART or schedule")?;
        let start = datetime(raw).ok_or("Invalid DTSTART")?;
        // Use UTC for arithmetic on the stored wall clock, never the process time zone.
        let mut source = format!("DTSTART:{}Z", start.format("%Y%m%dT%H%M%S"));
        for line in lines.iter().filter(|l| !l.is_empty() && !l.starts_with("DTSTART")) {
            source.push('\n');
            if line.starts_with("RDATE") || line.starts_with("EXDATE") {
                let (key, list) = line.split_once(':').ok_or("Invalid recurrence dates")?;
                source.push_str(if key.starts_with('R') { "RDATE:" } else { "EXDATE:" });
                for (i, s) in list.split(',').enumerate() {
                    if i > 0 {
                        source.push(',')
                    }
                    let mut dt = datetime(s).ok_or("Invalid recurrence date")?;
                    if !s.contains('T') {
                        dt = dt.date().and_time(start.time())
                    }
                    source.push_str(&dt.format("%Y%m%dT%H%M%SZ").to_string());
                }
            } else {
                source.push_str("RRULE:");
                for (i, part) in line.trim_start_matches("RRULE:").split(';').enumerate() {
                    if i > 0 {
                        source.push(';')
                    }
                    if let Some(s) = part.strip_prefix("UNTIL=") {
                        let mut dt = datetime(s).ok_or("Invalid UNTIL")?;
                        if !s.contains('T') {
                            dt = dt.date().and_time(start.time())
                        }
                        source.push_str(&dt.format("UNTIL=%Y%m%dT%H%M%SZ").to_string());
                    } else {
                        source.push_str(part)
                    }
                }
            }
        }
        let set = source.parse::<RRuleSet>().map_err(|e| e.to_string())?;
        Ok(Self { set, start, timed: raw.contains('T') })
    }
    pub fn from_task(t: &TaskNote) -> Result<Self, String> {
        Self::parse(t.recurrence.as_deref().ok_or("Not recurring")?, t.scheduled.as_deref())
    }
    /// Occurrences within both calendar dates, in order. Keep the rule validator's
    /// guard against invalid recurrences without imposing a result count on a date range.
    pub fn between(&self, first: NaiveDate, last: NaiveDate) -> impl Iterator<Item = NaiveDateTime> + use<> {
        (&self.set.clone().limit())
            .into_iter()
            .map(|dt| dt.naive_utc())
            .take_while(move |dt| first <= last && dt.date() <= last)
            .skip_while(move |dt| dt.date() < first)
    }

    /// The caller can ask for a prefix, for example to check membership.
    pub fn occurrences(&self, first: NaiveDate, last: NaiveDate, limit: u16) -> Vec<NaiveDateTime> {
        self.between(first, last).take(usize::from(limit)).collect()
    }
    pub fn contains(&self, day: NaiveDate) -> bool {
        !self.occurrences(day, day, 1).is_empty()
    }
    pub fn next(&self, t: &TaskNote) -> Option<String> {
        let recorded =
            t.complete_instances.iter().chain(&t.skipped_instances).collect::<std::collections::HashSet<_>>();
        (&self.set.clone().limit())
            .into_iter()
            .map(|d| d.naive_utc())
            .find(|dt| !recorded.contains(&dt.date().to_string()))
            .map(|dt| format(dt, self.timed))
    }
}

fn reanchor(text: &str, new: NaiveDateTime, clock: bool) -> String {
    let Some((head, tail)) = text.strip_prefix("DTSTART").and_then(|s| s.split_once(':')) else {
        return format!("DTSTART:{}\n{text}", new.format(if clock { "%Y%m%dT%H%M%SZ" } else { "%Y%m%d" }));
    };
    let end = tail.find([';', '\r', '\n']).unwrap_or(tail.len());
    let (old, rest) = tail.split_at(end);
    let suffix = if clock { new.format("T%H%M%SZ").to_string() } else { old.get(8..).unwrap_or_default().into() };
    format!("DTSTART{head}:{}{suffix}{rest}", new.format("%Y%m%d"))
}
fn scheduled(t: &TaskNote) -> Option<NaiveDateTime> {
    datetime(t.scheduled.as_deref()?)
}
fn original(t: &TaskNote) -> Option<NaiveDate> {
    t.extra.get("recurrence_original_date")?.as_str()?.parse().ok()
}
fn place(t: &mut TaskNote, value: String, keep_offset: bool) {
    if keep_offset
        && let (Some(old), Some(new), Some(due)) = (scheduled(t), datetime(&value), t.due.as_deref())
        && let Some(day) = datetime(due).and_then(|d| d.checked_add_signed(new.date() - old.date()))
    {
        t.due = Some(format(day, due.contains('T')))
    }
    t.scheduled = Some(value);
}
pub fn reschedule(t: &mut TaskNote, value: &str, keep_offset: bool) -> Result<(), String> {
    let rule = Rule::from_task(t)?;
    let new = datetime(value).ok_or("Invalid schedule")?;
    let day = new.date().to_string();
    if t.recurrence_anchor.as_deref() == Some("completion") {
        t.recurrence = t.recurrence.as_ref().map(|r| reanchor(r, new, value.contains('T')));
        t.complete_instances.retain(|d| d < &day);
        t.skipped_instances.retain(|d| d < &day);
        t.extra.shift_remove("recurrence_original_date");
    } else if let Some(id) = original(t).or_else(|| scheduled(t).map(|d| d.date()).filter(|d| rule.contains(*d))) {
        if id == new.date() {
            t.extra.shift_remove("recurrence_original_date");
        } else {
            t.extra.insert("recurrence_original_date".into(), json!(id.to_string()));
        }
    } else {
        t.complete_instances.retain(|d| d != &day);
        t.skipped_instances.retain(|d| d != &day);
    }
    place(t, value.into(), keep_offset);
    Ok(())
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Complete,
    Skip,
    Clear,
}
pub fn reconcile(t: &mut TaskNote, day: NaiveDate, action: Action) {
    let key = day.to_string();
    t.complete_instances.retain(|d| d != &key);
    t.skipped_instances.retain(|d| d != &key);
    match action {
        Action::Complete => t.complete_instances.push(key),
        Action::Skip => t.skipped_instances.push(key),
        Action::Clear => {}
    }
}
pub fn record(
    t: &mut TaskNote,
    day: NaiveDate,
    action: Action,
    statuses: &[Choice],
    reset: bool,
    keep_offset: bool,
) -> Result<(), String> {
    let rule = Rule::from_task(t)?;
    let mut changed = t.clone();
    let completion = t.recurrence_anchor.as_deref() == Some("completion");
    let id = if action == Action::Clear || completion {
        day
    } else if let Some(id) = original(t).filter(|_| scheduled(t).is_some_and(|d| d.date() == day)) {
        id
    } else if rule.contains(day) {
        day
    } else {
        original(t).or_else(|| rule.next(t).as_deref().and_then(datetime).map(|dt| dt.date())).ok_or("Series ended")?
    };
    reconcile(&mut changed, id, action);
    if completion && action == Action::Complete {
        // A rule without a start took its time from the schedule.
        let anchor = |r: &String| reanchor(r, day.and_time(rule.start.time()), rule.timed && !r.starts_with("DTSTART"));
        changed.recurrence = t.recurrence.as_ref().map(anchor);
    }
    let done = statuses.iter().find(|s| s.completed);
    if let Some(next) = Rule::from_task(&changed)?.next(&changed) {
        if original(t).is_none_or(|d| d == id) {
            changed.extra.shift_remove("recurrence_original_date");
            // A rule that names only days keeps the time of the task.
            let time = t.scheduled.as_deref().and_then(|s| s.split_once('T')).filter(|_| !next.contains('T'));
            let next = time.map_or_else(|| next.clone(), |(_, time)| format!("{next}T{time}"));
            place(&mut changed, next, keep_offset);
        }
        if (reset || changed.completed_date.is_some())
            && let Some(s) = done.and_then(|s| next_status(statuses, &s.value))
        {
            changed.status.clone_from(&s.value)
        }
        changed.completed_date = None;
    } else if let Some(s) = done {
        changed.status.clone_from(&s.value);
        changed.completed_date = Some(day.to_string());
    }
    *t = changed;
    Ok(())
}

pub fn materialize(parent: &TaskNote, link: &str, id: NaiveDate, placement: &str) -> TaskNote {
    let mut child = parent.clone();
    place(&mut child, placement.into(), true);
    child.recurrence = None;
    child.recurrence_anchor = None;
    child.completed_date = None;
    child.date_created = None;
    child.date_modified = None;
    child.archived = false;
    child.time_entries.clear();
    child.complete_instances.clear();
    child.skipped_instances.clear();
    child.extra.retain(|key, _| {
        !key.starts_with("occurrence")
            && !key.starts_with("recurrence_")
            && !key.starts_with("google")
            && !key.starts_with("microsoft")
            && !matches!(key.as_str(), "icsEventId" | "id")
    });
    child.extra.insert("recurrence_parent".into(), json!(link));
    child.extra.insert("occurrence_date".into(), json!(id.to_string()));
    child
}
pub fn child_for<'a>(children: &'a [TaskNote], link: &str, id: NaiveDate) -> Option<&'a TaskNote> {
    let date = id.to_string();
    children.iter().find(|t| {
        t.extra.get("recurrence_parent").and_then(Value::as_str) == Some(link)
            && t.extra.get("occurrence_date").and_then(Value::as_str) == Some(&date)
    })
}
pub fn generate_next(parent: &TaskNote, action: Action) -> bool {
    parent.extra.get("occurrence_materialization").and_then(Value::as_str) == Some("on_completion")
        && (action == Action::Complete
            || action == Action::Skip
                && parent.extra.get("occurrence_next_trigger").and_then(Value::as_str) == Some("completion_or_skip"))
}
pub fn variables(id: NaiveDate) -> BTreeMap<String, String> {
    [("Date", "%F"), ("Week", "%G-W%V"), ("Month", "%Y-%m"), ("Year", "%Y"), ("MonthName", "%B")]
        .into_iter()
        .map(|(key, f)| (format!("occurrence{key}"), id.format(f).to_string()))
        .collect()
}
/// A pattern day change produces a child plan, a same-day time edit updates the series.
pub fn move_pattern(t: &mut TaskNote, link: &str, id: NaiveDate, value: &str) -> Result<Option<TaskNote>, String> {
    let rule = Rule::from_task(t)?;
    let dt = datetime(value).ok_or("Invalid placement")?;
    if id != dt.date() || rule.timed != value.contains('T') {
        return Ok(Some(materialize(t, link, id, value)));
    }
    if rule.timed {
        t.recurrence = t.recurrence.as_ref().map(|r| reanchor(r, rule.start.date().and_time(dt.time()), true));
    }
    Ok(None)
}
