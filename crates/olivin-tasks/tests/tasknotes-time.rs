#![cfg(test)]

use chrono::{DateTime, TimeDelta, Utc};
use chrono_tz::{Europe::Berlin, UTC};
use olivin_core::VaultPath;
use olivin_tasks::{TaskNote, ics::*, model::Reminder, notes::statuses, time::*};
fn now() -> DateTime<Utc> {
    "2026-03-29T12:00:00Z".parse().unwrap()
}
#[test]
fn h01_h02_latest_grouped_catch_up_deduplicates() {
    let mut t = TaskNote { due: Some("2026-03-29T14:00".into()), ..Default::default() };
    let mut r = Reminder {
        id: "a".into(),
        kind: "relative".into(),
        related_to: Some("due".into()),
        offset: Some("-PT15M".into()),
        ..Default::default()
    };
    upsert(&mut t, r.clone());
    r.offset = Some("-PT5M".into());
    upsert(&mut t, r);
    assert_eq!(t.reminders.len(), 1);
    upsert(
        &mut t,
        Reminder {
            id: "b".into(),
            kind: "absolute".into(),
            absolute_time: Some("2026-03-29T11:00:00Z".into()),
            ..Default::default()
        },
    );
    let mut seen = Default::default();
    let tasks = [("1", &t), ("2", &t), ("3", &t), ("4", &t)];
    let since = now() - TimeDelta::days(2);
    let result = catch_up(tasks, &statuses(), Berlin, since, now(), &mut seen);
    assert!(result.grouped);
    assert_eq!(result.notices.len(), 4);
    assert!(result.notices.iter().all(|n| n.at == now() - TimeDelta::minutes(5)));
    assert!(catch_up(tasks, &statuses(), Berlin, since, now(), &mut seen).notices.is_empty());
}
#[test]
fn n26_archive_rechecks_series_status_and_delay() {
    let mut status = statuses().remove(1);
    status.archive_minutes = Some(5);
    let mut t = TaskNote { status: status.value.clone(), ..Default::default() };
    assert_eq!(archive_due(&t, &status, now()), Some(now() + TimeDelta::minutes(5)));
    t.recurrence = Some("FREQ=DAILY".into());
    assert_eq!(archive_due(&t, &status, now()), None);
}
#[test]
fn h03_h04_concurrent_timers_and_manual_log() {
    let mut a = TaskNote::default();
    let mut b = TaskNote::default();
    let later = now() + TimeDelta::hours(1);
    assert!(start(&mut a, now()));
    assert!(!start(&mut a, now()));
    assert!(start(&mut b, now()));
    assert!(stop(&mut a, later));
    assert_eq!(total(&a), TimeDelta::hours(1));
    assert_eq!(total(&b), TimeDelta::zero());
    assert!(log(later, now(), None).is_none());
    a.time_entries.push(log(now(), later, None).unwrap());
    assert_eq!(total(&a), TimeDelta::hours(2));
}
#[test]
fn h05_h06_sleep_pause_manual_tracker_and_fallback_history() {
    let mut p = Pomodoro::default();
    let mut t = TaskNote::default();
    let mut h = History::default();
    let min = TimeDelta::minutes;
    assert!(p.start(now(), Some(&mut t)));
    assert!(p.pause(now() + min(5), Some(&mut t)));
    assert!(p.start(now() + min(10), Some(&mut t)));
    assert_eq!(p.finish, Some(now() + min(30)));
    let s = p.tick(now() + min(60), Some(&mut t)).unwrap();
    assert_eq!(s.elapsed, min(25));
    assert_eq!(total(&t), min(25));
    assert_eq!(p.phase, Phase::Short);
    h.save(s.clone(), true);
    h.save(s, false);
    assert_eq!(h.recent().len(), 2);
    assert_eq!(h.stats(now().date_naive(), now().date_naive(), UTC).completed, 1);
    p.reset(now(), None);
    start(&mut t, now());
    p.start(now(), Some(&mut t));
    p.stop(now() + min(2), Some(&mut t));
    assert!(stop(&mut t, now() + min(4)));
}
#[test]
fn h07_block_move_preserves_links() {
    let mut b =
        TimeBlock { title: "work".into(), start: now(), end: now() + TimeDelta::hours(1), tasks: vec!["[[A]]".into()] };
    assert!(!b.move_to(now(), now()));
    assert!(b.move_to(now(), now() + TimeDelta::hours(2)));
    assert_eq!(b.tasks, ["[[A]]"]);
}
const FEED: &str = r"BEGIN:VCALENDAR
X-WR-CALNAME:owner@example.org
BEGIN:VEVENT
UID:team
DTSTART;TZID=Europe/Berlin:20260328T090000
DURATION:PT45M
RRULE:FREQ=DAILY;COUNT=4
SUMMARY:Team\, Re
 view
LOCATION:Room A
ATTENDEE;PARTSTAT=DECLINED:mailto:guest@example.org
END:VEVENT
BEGIN:VEVENT
UID:team
RECURRENCE-ID:20260330T070000Z
STATUS:CANCELLED
END:VEVENT
BEGIN:VEVENT
UID:team
RECURRENCE-ID:20260331T070000Z
ATTENDEE;PARTSTAT=DECLINED:mailto:owner@example.org
END:VEVENT
END:VCALENDAR";
#[test]
fn h12_h13_h14_feed_exceptions_dst_and_meeting_links() {
    assert!(Source::url("http://example.org", Some("owner".into())).is_none());
    let events = parse(FEED, now().date_naive(), UTC);
    assert_eq!(events.len(), 2);
    let a = events.first().unwrap();
    let b = events.last().unwrap();
    assert_eq!(b.start - a.start, TimeDelta::hours(23));
    assert_eq!(a.title, "Team, Review");
    let mut t = a.task(Berlin, false);
    assert_eq!(t.time_estimate, Some(45));
    assert_eq!(t.contexts, ["Room A"]);
    assert_eq!(t.scheduled.as_deref(), Some("2026-03-28T09:00"));
    b.link(&mut t, true);
    b.link(&mut t, true);
    assert_eq!(t.extra.get("icsEventId").unwrap().as_array().unwrap().len(), 2);
    assert_eq!(t.tags, ["ics_event"]);
    assert_eq!(a.variables("Work").get("icsEventSubscription").unwrap(), "Work");
}
#[test]
fn h15_export_folds_roundtrips_and_filters() {
    let t = TaskNote { title: "É;中文,\\".repeat(15), due: Some("2026-03-29".into()), ..Default::default() };
    let mut other = t.clone();
    other.archived = true;
    let options = Export {
        exclude_archived: true,
        path: Some(VaultPath::new("a.ics").unwrap()),
        interval_minutes: Some(15),
        ..Default::default()
    };
    assert_eq!(options.next(now()), Some(now() + TimeDelta::minutes(15)));
    let text = export([("A", &t), ("B", &other)], &options, &statuses(), now());
    assert!(text.lines().all(|s| s.len() <= 75));
    let events = parse(&text, now().date_naive(), UTC);
    assert_eq!(events.len(), 1);
    let a = events.first().unwrap();
    assert!(a.all_day);
    assert_eq!(a.title, t.title);
    assert_eq!(a.end - a.start, TimeDelta::days(1));
}
