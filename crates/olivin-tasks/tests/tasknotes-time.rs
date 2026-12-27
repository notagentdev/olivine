#![cfg(test)]

use chrono::{DateTime, TimeDelta, Utc};
use chrono_tz::{Europe::Berlin, UTC};
use olivin_core::VaultPath;
use olivin_tasks::{TaskNote, ics::*, model::Reminder, notes::statuses, time::*};
fn now() -> DateTime<Utc> {
    "2026-03-29T12:00:00Z".parse().unwrap()
}
#[test]
fn absolute_reminders_skip_dst_gaps_and_choose_the_first_repeated_minute() {
    let at = |value: &str| {
        due(
            &Reminder { kind: "absolute".into(), absolute_time: Some(value.into()), ..Default::default() },
            &TaskNote::default(),
            Berlin,
        )
    };
    assert_eq!(at("2026-03-29T02:30"), None);
    assert_eq!(at("2026-10-25T02:30"), at("2026-10-25T00:30:00Z"));
    assert_eq!(at("2026-10-25T02:30:00+01:00"), Some("2026-10-25T01:30:00Z".parse().unwrap()));
}

#[test]
fn relative_reminders_reject_incomplete_and_overflowing_offsets() {
    let task = TaskNote { scheduled: Some("2026-03-29T14:00".into()), ..Default::default() };
    let at = |offset: &str| {
        due(
            &Reminder {
                kind: "relative".into(),
                related_to: Some("scheduled".into()),
                offset: Some(offset.into()),
                ..Default::default()
            },
            &task,
            Berlin,
        )
    };
    assert_eq!(at("-P1DT2H30M"), Some(now() - TimeDelta::minutes(1590)));
    for bad in ["", "PT", "P1H", "PT1H30", "P9223372036854775807W"] {
        assert_eq!(at(bad), None, "{bad}");
    }
}

#[test]
fn timed_export_preserves_escaped_identity_and_uses_estimate_without_later_due() {
    let uid = "Über,计划;1\\2";
    let t = TaskNote {
        scheduled: Some("2026-03-29T14:00".into()),
        due: Some("2026-03-28".into()),
        time_estimate: Some(85),
        ..Default::default()
    };
    let text = export([(uid, &t)], &Export::default(), &statuses(), now());
    let events = parse(&text, now().date_naive(), Berlin);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].uid, uid);
    assert_eq!(events[0].start, now());
    assert_eq!(events[0].end, now() + TimeDelta::minutes(85));
}

#[test]
fn all_day_end_is_exclusive_local_midnight_across_dst() {
    let feed = "BEGIN:VEVENT\r\nUID:holiday\r\nDTSTART;VALUE=DATE:20260329\r\nDTEND;VALUE=DATE:20260330\r\nEND:VEVENT";
    let events = parse(feed, now().date_naive(), Berlin);
    assert!(events[0].all_day);
    assert_eq!(events[0].end - events[0].start, TimeDelta::hours(23));
}

#[test]
fn utc_until_and_exclusion_follow_the_series_clock_across_fall_back() {
    let feed = "BEGIN:VEVENT\nUID:a\nDTSTART;TZID=Europe/Berlin:20261024T090000\nRRULE:FREQ=DAILY;UNTIL=20261026T080000Z\nEXDATE:20261025T080000Z\nEND:VEVENT";
    let events = parse(feed, now().date_naive(), UTC);
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].start, "2026-10-24T07:00:00Z".parse::<DateTime<Utc>>().unwrap());
    assert_eq!(events[1].start - events[0].start, TimeDelta::hours(49));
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
fn catch_up_ignores_closed_skipped_and_out_of_window_reminders() {
    let mut t =
        TaskNote { due: Some("2026-03-29T12:00".into()), recurrence: Some("FREQ=DAILY".into()), ..Default::default() };
    let mut r = Reminder::default();
    assert_eq!(due(&r, &t, UTC), None);
    r.kind = "relative".into();
    r.related_to = Some("unknown".into());
    r.offset = Some("-PT30S".into());
    assert_eq!(due(&r, &t, UTC), None);
    r.related_to = Some("due".into());
    assert_eq!(due(&r, &t, UTC), Some(now() - TimeDelta::seconds(30)));
    t.reminders.push(r);
    let count = |task: &TaskNote, seconds| {
        catch_up([("A", task)], &statuses(), UTC, now() - TimeDelta::seconds(seconds), now(), &mut Default::default())
            .notices
            .len()
    };
    assert_eq!(count(&t, 30), 0);
    assert_eq!(count(&t, 31), 1);
    t.skipped_instances.push("2026-03-29".into());
    assert_eq!(count(&t, 31), 0);
    t.skipped_instances.clear();
    t.archived = true;
    assert_eq!(count(&t, 31), 0);
}

#[test]
fn automatic_breaks_follow_cadence_and_count_only_in_range() {
    let mut p = Pomodoro::default();
    p.intervals.auto_start = true;
    p.intervals.cadence = 2;
    let mut h = History::default();
    assert!(p.start(now(), None));
    assert!(!p.start(now(), None));
    assert!(p.tick(now(), None).is_none());
    for (minute, phase) in [(25, Phase::Short), (30, Phase::Focus), (55, Phase::Long), (70, Phase::Focus)] {
        let at = now() + TimeDelta::minutes(minute);
        assert_eq!(p.finish, Some(at));
        h.save(p.tick(at, None).unwrap(), true);
        assert_eq!(p.phase, phase);
    }
    let day = now().date_naive();
    assert_eq!(h.stats(day, day, UTC).breaks, TimeDelta::minutes(20));
    let tomorrow = day.succ_opt().unwrap();
    assert_eq!(h.stats(tomorrow, tomorrow, UTC).breaks, TimeDelta::zero());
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
    assert!(!stop(&mut a, later));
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
    let mut b = TimeBlock {
        title: "work".into(),
        start: now(),
        end: now() + TimeDelta::hours(1),
        tasks: vec!["[[A]]".into()],
        ..Default::default()
    };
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
fn feed_preserves_a_trailing_escape_and_promotes_legacy_ids() {
    assert!(Source::url("https://example.org", Some("owner".into())).is_some());
    let feed = "BEGIN:VCALENDAR\nEND:VEVENT\nBEGIN:VEVENT\nUID:new\nDTSTART:20260329T120000Z\nRRULE:FREQ=DAILY;COUNT=2\nEXDATE:invalidTtime\nSUMMARY:Hello\\\nEND:VEVENT\nEND:VCALENDAR";
    let events = parse(feed, now().date_naive(), UTC);
    let event = events.first().unwrap();
    assert_eq!(event.title, "Hello\\");
    let mut t = TaskNote::default();
    t.extra.insert("icsEventId".into(), serde_json::json!("old"));
    event.link(&mut t, false);
    event.link(&mut t, false);
    assert_eq!(t.extra.get("icsEventId"), Some(&serde_json::json!(["old", event.id(false)])));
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
