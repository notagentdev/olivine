//! Clocks are supplied by the caller. Stored task dates are civil; tracker timestamps are instants.
use crate::{
    TaskNote,
    model::{Reminder, TimeEntry},
    notes::Choice,
    rrule::datetime,
};
use chrono::{DateTime, Days, NaiveDate, TimeDelta, TimeZone, Utc};
use chrono_tz::Tz;
use std::collections::HashSet;

pub fn zone(mdbase: Option<&str>, preference: Option<&str>, device: Tz) -> Tz {
    mdbase.into_iter().chain(preference).find_map(|s| s.parse().ok()).unwrap_or(device)
}
pub fn shift(s: &str, days: i32, remove_time: bool) -> Option<String> {
    let dt = datetime(s)?;
    let delta = Days::new(u64::from(days.unsigned_abs()));
    let shifted = if days < 0 { dt.checked_sub_days(delta) } else { dt.checked_add_days(delta) }?;
    Some(shifted.format(if s.contains('T') && !remove_time { "%FT%H:%M" } else { "%F" }).to_string())
}
fn instant(value: &str, zone: Tz) -> Option<DateTime<Utc>> {
    value.parse().ok().or_else(|| zone.from_local_datetime(&datetime(value)?).earliest().map(|d| d.to_utc()))
}
pub(crate) fn duration(offset: &str) -> Option<TimeDelta> {
    let mut time = false;
    let mut total = 0i64;
    let mut digits = String::new();
    let mut any = false;
    for c in offset.trim_start_matches(['-', '+']).strip_prefix('P')?.chars() {
        if c == 'T' && !time && digits.is_empty() {
            time = true;
            continue;
        }
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        let scale = match (time, c) {
            (false, 'W') => 604800,
            (false, 'D') => 86400,
            (true, 'H') => 3600,
            (true, 'M') => 60,
            (true, 'S') => 1,
            _ => return None,
        };
        total = total.checked_add(digits.parse::<i64>().ok()?.checked_mul(scale)?)?;
        digits.clear();
        any = true;
    }
    if !any || !digits.is_empty() {
        return None;
    }
    TimeDelta::try_seconds(if offset.starts_with('-') { -total } else { total })
}
fn anchor<'a>(r: &Reminder, t: &'a TaskNote) -> Option<&'a str> {
    match r.related_to.as_deref()? {
        "due" => t.due.as_deref(),
        "scheduled" => t.scheduled.as_deref(),
        _ => None,
    }
}
pub fn due(r: &Reminder, t: &TaskNote, zone: Tz) -> Option<DateTime<Utc>> {
    match r.kind.as_str() {
        "absolute" => instant(r.absolute_time.as_deref()?, zone),
        "relative" => instant(anchor(r, t)?, zone)?.checked_add_signed(duration(r.offset.as_deref()?)?),
        _ => None,
    }
}
pub fn upsert(t: &mut TaskNote, r: Reminder) {
    if let Some(row) = t.reminders.iter_mut().find(|row| row.id == r.id) { *row = r } else { t.reminders.push(r) }
}
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct Notice {
    pub task: String,
    pub reminder: String,
    pub at: DateTime<Utc>,
}
#[derive(Debug, Default)]
pub struct Delivery {
    pub notices: Vec<Notice>,
    pub grouped: bool,
}
pub fn catch_up<'a>(
    tasks: impl IntoIterator<Item = (&'a str, &'a TaskNote)>,
    statuses: &[Choice],
    zone: Tz,
    since: DateTime<Utc>,
    now: DateTime<Utc>,
    seen: &mut HashSet<Notice>,
) -> Delivery {
    let cutoff = since.max(now.checked_sub_signed(TimeDelta::hours(24)).unwrap_or(since));
    let mut notices = Vec::new();
    for (id, t) in tasks {
        if t.archived || statuses.iter().any(|s| s.completed && s.value == t.status) {
            continue;
        }
        let latest = t
            .reminders
            .iter()
            .filter_map(|r| {
                let at = due(r, t, zone)?;
                if at <= cutoff || at > now {
                    return None;
                }
                if t.recurrence.is_some() {
                    let day = anchor(r, t)
                        .and_then(datetime)
                        .map(|d| d.date())
                        .unwrap_or_else(|| at.with_timezone(&zone).date_naive())
                        .to_string();
                    if t.complete_instances.contains(&day) || t.skipped_instances.contains(&day) {
                        return None;
                    }
                }
                let notice = Notice { task: id.into(), reminder: r.id.clone(), at };
                seen.insert(notice.clone()).then_some(notice)
            })
            .max_by_key(|n| n.at);
        if let Some(n) = latest {
            notices.push(n)
        }
    }
    Delivery { grouped: notices.len() > 3, notices }
}
pub fn archive_due(t: &TaskNote, status: &Choice, entered: DateTime<Utc>) -> Option<DateTime<Utc>> {
    if t.archived || t.status != status.value || (t.recurrence.is_some() && !status.completed) {
        return None;
    }
    let minutes = status.archive_minutes.filter(|n| (1..=525600).contains(n))?;
    entered.checked_add_signed(TimeDelta::minutes(i64::from(minutes)))
}

pub fn start(t: &mut TaskNote, now: DateTime<Utc>) -> bool {
    if t.time_entries.iter().any(|e| e.end.is_none()) {
        return false;
    }
    t.time_entries.push(TimeEntry { start: now.to_rfc3339(), ..Default::default() });
    true
}
pub fn stop(t: &mut TaskNote, now: DateTime<Utc>) -> bool {
    let Some(e) =
        t.time_entries.iter_mut().find(|e| e.end.is_none() && e.start.parse::<DateTime<Utc>>().is_ok_and(|d| d <= now))
    else {
        return false;
    };
    e.end = Some(now.to_rfc3339());
    true
}
pub fn log(start: DateTime<Utc>, end: DateTime<Utc>, description: Option<String>) -> Option<TimeEntry> {
    (end > start).then(|| TimeEntry { start: start.to_rfc3339(), end: Some(end.to_rfc3339()), description })
}
pub fn total(t: &TaskNote) -> TimeDelta {
    t.time_entries
        .iter()
        .filter_map(|e| {
            let a = e.start.parse::<DateTime<Utc>>().ok()?;
            let b = e.end.as_ref()?.parse::<DateTime<Utc>>().ok()?;
            (b >= a).then_some(b - a)
        })
        .fold(TimeDelta::zero(), |sum, d| sum.checked_add(&d).unwrap_or(TimeDelta::MAX))
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Focus,
    Short,
    Long,
}
#[derive(Debug, Clone)]
pub struct Intervals {
    pub focus: u32,
    pub short: u32,
    pub long: u32,
    pub cadence: u32,
    pub auto_start: bool,
}
impl Default for Intervals {
    fn default() -> Self {
        Self { focus: 25, short: 5, long: 15, cadence: 4, auto_start: false }
    }
}
#[derive(Debug, Default)]
pub struct Pomodoro {
    pub phase: Phase,
    pub intervals: Intervals,
    pub completed: u32,
    pub finish: Option<DateTime<Utc>>,
    started: Option<DateTime<Utc>>,
    paused: Option<TimeDelta>,
    owned: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub phase: Phase,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub elapsed: TimeDelta,
    pub completed: bool,
}
impl Pomodoro {
    /// What is left of a paused session.
    pub fn paused(&self) -> Option<TimeDelta> {
        self.paused
    }
    /// What a session of the present phase lasts.
    fn length(&self) -> TimeDelta {
        TimeDelta::minutes(i64::from(
            match self.phase {
                Phase::Focus => self.intervals.focus,
                Phase::Short => self.intervals.short,
                Phase::Long => self.intervals.long,
            }
            .max(1),
        ))
    }
    pub fn start(&mut self, now: DateTime<Utc>, task: Option<&mut TaskNote>) -> bool {
        if self.finish.is_some() {
            return false;
        }
        let Some(end) = now.checked_add_signed(self.paused.unwrap_or_else(|| self.length())) else { return false };
        self.finish = Some(end);
        self.paused = None;
        self.started.get_or_insert(now);
        if self.phase == Phase::Focus
            && let Some(t) = task
            && start(t, now)
        {
            self.owned = Some(now.to_rfc3339())
        }
        true
    }
    fn release(&mut self, now: DateTime<Utc>, task: Option<&mut TaskNote>) {
        if let (Some(key), Some(t)) = (self.owned.take(), task)
            && t.time_entries.iter().any(|e| e.end.is_none() && e.start == key)
        {
            stop(t, now);
        }
    }
    pub fn pause(&mut self, now: DateTime<Utc>, task: Option<&mut TaskNote>) -> bool {
        let Some(end) = self.finish.filter(|d| *d > now) else { return false };
        self.paused = Some(end - now);
        self.finish = None;
        self.release(now, task);
        true
    }
    pub fn stop(&mut self, now: DateTime<Utc>, task: Option<&mut TaskNote>) -> Option<Session> {
        let start = self.started.take()?;
        let end = self.finish.take();
        let remaining = self.paused.take().or_else(|| end.map(|d| d - now)).unwrap_or_default().max(TimeDelta::zero());
        let at = end.unwrap_or(now).min(now);
        self.release(at, task);
        Some(Session {
            phase: self.phase,
            start,
            end: at,
            elapsed: self.length() - remaining,
            completed: remaining.is_zero(),
        })
    }
    pub fn reset(&mut self, now: DateTime<Utc>, task: Option<&mut TaskNote>) {
        self.stop(now, task);
        self.phase = Phase::Focus;
        self.completed = 0;
    }
    pub fn tick(&mut self, now: DateTime<Utc>, mut task: Option<&mut TaskNote>) -> Option<Session> {
        if self.finish? > now {
            return None;
        }
        let session = self.stop(now, task.as_deref_mut())?;
        self.phase = if self.phase == Phase::Focus {
            self.completed = self.completed.saturating_add(1);
            if self.completed.is_multiple_of(self.intervals.cadence.max(1)) { Phase::Long } else { Phase::Short }
        } else {
            Phase::Focus
        };
        if self.intervals.auto_start {
            self.start(now, task);
        }
        Some(session)
    }
}
#[derive(Default, Debug)]
pub struct History {
    pub daily: Vec<Session>,
    pub fallback: Vec<Session>,
}
impl History {
    pub fn save(&mut self, session: Session, daily_written: bool) {
        if daily_written { &mut self.daily } else { &mut self.fallback }.push(session)
    }
    pub fn recent(&self) -> Vec<&Session> {
        let mut all = self.daily.iter().chain(&self.fallback).collect::<Vec<_>>();
        all.sort_by_key(|s| std::cmp::Reverse(s.start));
        all
    }
    pub fn stats(&self, first: NaiveDate, last: NaiveDate, zone: Tz) -> Stats {
        let mut result = Stats::default();
        for s in &self.daily {
            if !(first..=last).contains(&s.start.with_timezone(&zone).date_naive()) {
                continue;
            }
            if s.phase == Phase::Focus {
                result.focus += s.elapsed;
                result.attempted += 1;
                result.completed += usize::from(s.completed)
            } else {
                result.breaks += s.elapsed
            }
        }
        result
    }
}
#[derive(Default, Debug)]
pub struct Stats {
    pub focus: TimeDelta,
    pub breaks: TimeDelta,
    pub attempted: usize,
    pub completed: usize,
}
/// A time block of a daily note (H07); `tasks` are the links of its `attachments`. An empty `id` is a block not written yet.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TimeBlock {
    pub id: String,
    pub title: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub tasks: Vec<String>,
    pub color: Option<String>,
    pub description: Option<String>,
}
impl TimeBlock {
    pub fn move_to(&mut self, start: DateTime<Utc>, end: DateTime<Utc>) -> bool {
        if end <= start {
            return false;
        }
        self.start = start;
        self.end = end;
        true
    }
}
