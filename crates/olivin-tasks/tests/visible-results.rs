#![cfg(test)]
use chrono::{NaiveDate, TimeDelta};
use chrono_tz::UTC;
use olivin_tasks::{
    Dialect, capture, ics, line,
    rrule::Rule,
    time::{History, Phase, Session},
};

#[test]
fn visible_results_include_late_capture_and_dependency_matches_in_order() {
    let choices: Vec<_> = (0..27)
        .map(|i| capture::Suggestion { value: i.to_string(), label: format!("Item {i}"), tokens: vec!["alias".into()] })
        .collect();
    let matches = capture::suggest(&choices, "ALIAS");
    assert_eq!(matches.len(), 27);
    assert_eq!(matches[26].value, "26");
    let tasks: Vec<_> = (0..27).map(|i| line::parse(&format!("- [ ] Item {i}"), Dialect::Emoji, "").unwrap()).collect();
    let found = line::dependency_matches(&tasks, "ITEM");
    assert_eq!(found.len(), 27);
    assert_eq!(found[26].description, "Item 26");
}

#[test]
fn visible_results_include_daily_and_fallback_sessions_in_time_order() {
    let mut history = History::default();
    let now = "2026-03-29T12:00:00Z".parse::<chrono::DateTime<chrono::Utc>>().unwrap();
    let elapsed = TimeDelta::minutes(25);
    for hour in 0..23 {
        let start = now + TimeDelta::hours(hour);
        history.save(
            Session { phase: Phase::Focus, start, end: start + elapsed, elapsed, completed: true },
            hour % 2 == 0,
        );
    }
    let recent = history.recent();
    assert_eq!(recent.len(), 23);
    assert_eq!(recent[0].start, now + TimeDelta::hours(22));
    assert_eq!(recent[22].start, now);
}

#[test]
fn visible_results_keep_hourly_events_after_three_thousand_and_bound_the_window() {
    let today = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    let feed = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:hourly\nDTSTART:20260101T000000Z\nDURATION:PT10M\nRRULE:FREQ=HOURLY;COUNT=3120\nEXDATE:20260101T030000Z\nEND:VEVENT\nEND:VCALENDAR";
    let events = ics::parse(feed, today, UTC);
    assert_eq!(events.len(), 3119);
    assert_eq!(events.last().unwrap().start - events.first().unwrap().start, TimeDelta::hours(3119));
    let rule = Rule::parse("FREQ=MINUTELY", Some("2026-01-01T00:00")).unwrap();
    let last = today + TimeDelta::days(46);
    assert_eq!(rule.between(today, last).count(), 47 * 24 * 60);
    assert_eq!(rule.between(last, today).count(), 0);
    assert_eq!(rule.between(last, last).count(), 1440);
}
