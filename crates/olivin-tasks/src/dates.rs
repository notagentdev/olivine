//! English dates for the task editor and inclusive date ranges for queries.

use chrono::{Datelike, Months, NaiveDate, TimeDelta, Weekday};

/// The editor prefers the next occurrence of an ambiguous weekday or partial date.
pub fn parse_day(text: &str, today: NaiveDate) -> Option<NaiveDate> {
    day(&text.trim().to_lowercase(), today, true)
}

fn shift(date: NaiveDate, days: i64) -> Option<NaiveDate> {
    date.checked_add_signed(TimeDelta::try_days(days)?)
}

fn months(date: NaiveDate, n: i32) -> Option<NaiveDate> {
    let delta = Months::new(n.unsigned_abs());
    if n < 0 { date.checked_sub_months(delta) } else { date.checked_add_months(delta) }
}

fn offset(word: &str) -> Option<i32> {
    match word {
        "last" => Some(-1),
        "this" => Some(0),
        "next" => Some(1),
        _ => None,
    }
}

fn day(text: &str, today: NaiveDate, future: bool) -> Option<NaiveDate> {
    match text {
        "today" | "td" => return Some(today),
        "tomorrow" | "tm" => return today.succ_opt(),
        "yesterday" | "yd" => return today.pred_opt(),
        "weekend" | "we" => return day("sat", today, future),
        "tw" | "this week" => return Some(today),
        "nw" | "next week" => return shift(today, 7),
        _ => {}
    }
    if let Ok(date) = text.parse::<NaiveDate>() {
        return Some(date);
    }
    let (prefix, name) = text.split_once(' ').unwrap_or(("", text));
    if let Ok(weekday) = name.parse::<Weekday>() {
        let diff = i64::from(weekday.num_days_from_monday()) - i64::from(today.weekday().num_days_from_monday());
        let n = match prefix {
            "last" => diff.rem_euclid(7) - 7,
            "next" => (diff - 1).rem_euclid(7) + 1,
            "this" => diff,
            "" if future => diff.rem_euclid(7),
            "" => (diff + 3).rem_euclid(7) - 3,
            _ => return None,
        };
        return shift(today, n);
    }
    let relative = text.strip_prefix("in ").unwrap_or(text);
    let ago = relative.strip_suffix(" ago");
    if let Some((count, unit)) = ago.unwrap_or(relative).split_once(' ') {
        let words =
            ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
        let number = words
            .iter()
            .position(|&w| w == count)
            .and_then(|n| i32::try_from(n).ok())
            .or_else(|| offset(count))
            .or_else(|| count.parse().ok());
        if let Some(n) = number {
            let n = if ago.is_some() { n.checked_neg()? } else { n };
            match unit.trim_end_matches('s') {
                "day" => return shift(today, n.into()),
                "week" => return shift(today, i64::from(n) * 7),
                "month" => return months(today, n),
                "quarter" => return months(today, n.checked_mul(3)?),
                "year" => return months(today, n.checked_mul(12)?),
                _ => {}
            }
        }
    }
    let words: Vec<_> = text
        .split_whitespace()
        .map(|word| {
            let word = word.trim_end_matches(',');
            if word.starts_with(|c: char| c.is_ascii_digit()) {
                word.trim_end_matches(char::is_alphabetic)
            } else {
                word
            }
        })
        .collect();
    let month = |name: &str| name.parse::<chrono::Month>().ok().map(|m| m.number_from_month());
    let (m, d, year) = match words.as_slice() {
        [name] => (month(name)?, 1, None),
        [a, b, rest @ ..] if rest.len() <= 1 => {
            let (m, d) = if let Some(m) = month(a) { (m, b) } else { (month(b)?, a) };
            (m, d.parse().ok()?, rest.first())
        }
        _ => return None,
    };
    if let Some(y) = year {
        return NaiveDate::from_ymd_opt(y.parse().ok()?, m, d);
    }
    (0..=if future { 8 } else { 0 })
        .filter_map(|n| NaiveDate::from_ymd_opt(today.year() + n, m, d))
        .find(|date| !future || *date >= today)
}

fn period(first: NaiveDate, length: u32) -> Option<(NaiveDate, NaiveDate)> {
    let end = if length == 0 { shift(first, 6)? } else { first.checked_add_months(Months::new(length))?.pred_opt()? };
    Some((first, end))
}

/// Queries use the current year and nearest weekday, and ISO weeks (Monday through Sunday).
pub fn parse_range(text: &str, today: NaiveDate) -> Option<(NaiveDate, NaiveDate)> {
    let text = text.trim().to_lowercase();
    let text = text.strip_prefix("in ").unwrap_or(&text);
    if let Some((a, b)) = text.split_once(' ') {
        if let Some(n) = offset(a) {
            if b == "week" {
                return period(shift(today, i64::from(n) * 7 - i64::from(today.weekday().num_days_from_monday()))?, 0);
            }
            let length = match b {
                "month" => 1,
                "quarter" => 3,
                "year" => 12,
                _ => 0,
            };
            if let Some(period_index) = today.month0().checked_div(length) {
                let date = NaiveDate::from_ymd_opt(today.year(), period_index * length + 1, 1)?;
                return period(months(date, n * i32::try_from(length).ok()?)?, length);
            }
        }
        if a.len() == 10 && b.len() == 10 && a.contains('-') && b.contains('-') {
            let (a, b) = (a.parse::<NaiveDate>().ok(), b.parse::<NaiveDate>().ok());
            let (from, to) = (a.or(b)?, b.or(a)?);
            return (from <= to).then_some((from, to));
        }
    }
    let (year, suffix) = text.split_once('-').unwrap_or((text, ""));
    if year.len() == 4 && year.bytes().all(|c| c.is_ascii_digit()) && !suffix.contains('-') {
        let y = year.parse().ok()?;
        if let Some(w) = suffix.strip_prefix('w').filter(|w| w.len() == 2) {
            return period(NaiveDate::from_isoywd_opt(y, w.parse().ok()?, Weekday::Mon)?, 0);
        }
        let (m, length) = match suffix.as_bytes() {
            [] if text.len() == 4 => (1, 12),
            [b'q', q @ b'1'..=b'4'] => (u32::from(q - b'1') * 3 + 1, 3),
            [_, _] => (suffix.parse().ok()?, 1),
            _ => return None,
        };
        return period(NaiveDate::from_ymd_opt(y, m, 1)?, length);
    }
    let date = day(text, today, false)?;
    Some((date, date))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_abbreviations_and_future_preference() {
        let today = "2024-12-25".parse().unwrap();
        for (phrase, expected) in [
            ("td", "2024-12-25"),
            ("tm ", "2024-12-26"),
            ("yd", "2024-12-24"),
            ("we", "2024-12-28"),
            ("tw", "2024-12-25"),
            ("nw", "2025-01-01"),
            ("tue", "2024-12-31"),
            ("6 oct", "2025-10-06"),
            ("25th May 2023", "2023-05-25"),
            ("in two weeks", "2025-01-08"),
            ("14 days ago", "2024-12-11"),
            ("last friday", "2024-12-20"),
            ("next monday", "2024-12-30"),
        ] {
            assert_eq!(parse_day(phrase, today), expected.parse().ok(), "{phrase}");
        }
    }

    #[test]
    fn inclusive_query_periods_and_nearest_dates() {
        let today = "2024-12-25".parse().unwrap();
        for (phrase, from, to) in [
            ("this week", "2024-12-23", "2024-12-29"),
            ("2025-W01", "2024-12-30", "2025-01-05"),
            ("last month", "2024-11-01", "2024-11-30"),
            ("next quarter", "2025-01-01", "2025-03-31"),
            ("this year", "2024-01-01", "2024-12-31"),
            ("2024-02", "2024-02-01", "2024-02-29"),
            ("2023-Q3", "2023-07-01", "2023-09-30"),
            ("2020", "2020-01-01", "2020-12-31"),
            ("2020-01-01 2021-01-01", "2020-01-01", "2021-01-01"),
            ("Tuesday", "2024-12-24", "2024-12-24"),
            ("May", "2024-05-01", "2024-05-01"),
        ] {
            assert_eq!(parse_range(phrase, today), Some((from.parse().unwrap(), to.parse().unwrap())), "{phrase}");
        }
        for invalid in [
            "wrong Tuesday",
            "2024-xyz",
            "2024-13",
            "2024-Q0",
            "2024-W54",
            "2024-02-30",
            "next semester",
            "2147483647 years",
        ] {
            assert!(parse_range(invalid, today).is_none());
        }
    }

    #[test]
    fn reads_iso_days_and_the_three_words() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        assert_eq!(parse_day("2026-01-02", today), NaiveDate::from_ymd_opt(2026, 1, 2));
        assert_eq!(parse_day(" Tomorrow ", today), NaiveDate::from_ymd_opt(2026, 12, 14));
        assert_eq!(parse_day("yesterday", today), NaiveDate::from_ymd_opt(2026, 12, 12));
        assert_eq!(parse_day("someday", today), None);
    }
}
