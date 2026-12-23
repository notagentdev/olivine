//! English recurrence rules on task lines (not task-note RRULEs).
use chrono::{Datelike, Days, Month, Months, NaiveDate, Weekday};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    text: String,
    pub when_done: bool,
    pattern: Pattern,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Pattern {
    Days(u64),
    Weeks(u64, Vec<Weekday>),
    Months(u32, Vec<Month>, Vec<Day>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Day {
    Number(u32),
    Last,
    Weekday(u32, bool, Weekday),
}

fn ordinal(word: &str) -> Option<u32> {
    match word {
        "first" => Some(1),
        "second" => Some(2),
        "third" => Some(3),
        "fourth" => Some(4),
        "fifth" => Some(5),
        _ => {
            let digits = word.trim_end_matches(char::is_alphabetic);
            let n = digits.parse().ok()?;
            let suffix = match n {
                1 | 21 | 31 => "st",
                2 | 22 => "nd",
                3 | 23 => "rd",
                _ => "th",
            };
            ((1..=31).contains(&n) && (word == digits || word.strip_prefix(digits) == Some(suffix))).then_some(n)
        }
    }
}

impl Day {
    fn parse(text: &str) -> Option<Self> {
        let text = text.strip_prefix("the ").unwrap_or(text);
        if text == "last" || text == "last day" {
            return Some(Self::Last);
        }
        let Some((rank, weekday)) = text.rsplit_once(' ') else { return ordinal(text).map(Self::Number) };
        let (n, reverse) = if rank == "last" {
            (1, true)
        } else if let Some(n) = rank.strip_suffix(" last") {
            (ordinal(n)?, true)
        } else {
            (ordinal(rank)?, false)
        };
        (n <= 5).then_some(Self::Weekday(n, reverse, weekday.parse().ok()?))
    }

    fn in_month(&self, first: NaiveDate) -> Option<NaiveDate> {
        let last = || first.checked_add_months(Months::new(1))?.pred_opt();
        match *self {
            Self::Number(n) => first.with_day(n),
            Self::Last => last(),
            Self::Weekday(n, reverse, weekday) => {
                let start = if reverse { last()? } else { first };
                let offset =
                    if reverse { start.weekday().days_since(weekday) } else { weekday.days_since(start.weekday()) };
                let days = Days::new(u64::from(offset + 7 * (n - 1)));
                let date = if reverse { start.checked_sub_days(days)? } else { start.checked_add_days(days)? };
                (date.month() == first.month()).then_some(date)
            }
        }
    }
}

fn list(text: &str) -> impl Iterator<Item = &str> {
    text.split(',').flat_map(|part| part.split(" and ")).map(str::trim)
}

fn pattern(text: &str) -> Option<Pattern> {
    let body = text.strip_prefix("every ")?;
    if body == "weekday" {
        return Some(Pattern::Weeks(1, vec![Weekday::Mon, Weekday::Tue, Weekday::Wed, Weekday::Thu, Weekday::Fri]));
    }
    let (unit, on) = body.split_once(" on ").map_or((body, None), |(u, o)| (u, Some(o)));
    let (n, unit) = match unit.split_once(' ') {
        Some((digits, unit)) if digits.bytes().all(|c| c.is_ascii_digit()) => (digits.parse::<u32>().ok()?, unit),
        _ => (1, unit),
    };
    if n == 0 {
        return None;
    }
    let weekdays = |s: &str| list(s).map(|d| d.parse().ok()).collect::<Option<Vec<Weekday>>>();
    let interval = match unit {
        "day" | "days" if on.is_none() => return Some(Pattern::Days(n.into())),
        "week" | "weeks" => {
            return Some(match on {
                None => Pattern::Days(u64::from(n) * 7),
                Some(days) => Pattern::Weeks(n.into(), weekdays(days)?),
            });
        }
        "month" | "months" => n,
        "year" | "years" => n.checked_mul(12)?,
        _ if n == 1 && on.is_none() => return Some(Pattern::Weeks(1, weekdays(unit)?)),
        _ if n == 1 => 1,
        _ => return None,
    };
    let months = match unit {
        "month" | "months" | "year" | "years" => vec![],
        _ => list(unit).map(|m| m.parse().ok()).collect::<Option<_>>()?,
    };
    let days = match on {
        None => vec![],
        Some(days) => list(days).map(Day::parse).collect::<Option<_>>()?,
    };
    Some(Pattern::Months(interval, months, days))
}

impl Rule {
    pub fn parse(text: &str) -> Result<Self, String> {
        let lower = text.to_ascii_lowercase();
        let body = lower.strip_suffix(" when done");
        let pattern = pattern(body.unwrap_or(&lower)).ok_or_else(|| format!("Invalid recurrence: {text}"))?;
        Ok(Self { text: text.into(), when_done: body.is_some(), pattern })
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// First occurrence strictly after the selected planning or completion date.
    pub fn next(&self, anchor: NaiveDate) -> Option<NaiveDate> {
        match &self.pattern {
            Pattern::Days(n) => anchor.checked_add_days(Days::new(*n)),
            Pattern::Weeks(n, weekdays) => {
                let today = u64::from(anchor.weekday().num_days_from_monday());
                let offset = weekdays
                    .iter()
                    .map(|d| {
                        let day = u64::from(d.num_days_from_monday());
                        if day > today { day - today } else { 7 * n + day - today }
                    })
                    .min()?;
                anchor.checked_add_days(Days::new(offset))
            }
            Pattern::Months(n, _, days) if days.is_empty() => anchor.checked_add_months(Months::new(*n)),
            Pattern::Months(n, months, days) => {
                let mut first = anchor.with_day(1)?;
                // The Gregorian calendar repeats after 400 years, including impossible rules like February 31.
                for _ in 0..=4800 {
                    if (months.is_empty() || months.iter().any(|m| m.number_from_month() == first.month()))
                        && let Some(date) = days.iter().filter_map(|d| d.in_month(first)).filter(|d| *d > anchor).min()
                    {
                        return Some(date);
                    }
                    first = first.checked_add_months(Months::new(*n))?;
                }
                None
            }
        }
    }
}

#[cfg(test)]
mod recur_tests {
    use super::*;

    #[test]
    fn examples_and_month_ends() {
        for (text, next) in [
            ("every 3 days", "2024-02-03"),
            ("every 10 days when done", "2024-02-10"),
            ("every weekday", "2024-02-01"),
            ("every Sunday", "2024-02-04"),
            ("every week on Sunday", "2024-02-04"),
            ("every week on Tuesday, Friday", "2024-02-02"),
            ("every 2 weeks", "2024-02-14"),
            ("every 3 weeks on Friday", "2024-02-02"),
            ("every month", "2024-02-29"),
            ("every 2 months", "2024-03-31"),
            ("every month on the 1st", "2024-02-01"),
            ("every month on the 23rd", "2024-02-23"),
            ("every month on the last", "2024-02-29"),
            ("every month on the 31st", "2024-03-31"),
            ("every month on the last Friday", "2024-02-23"),
            ("every month on the 2nd last Friday", "2024-02-16"),
            ("every 6 months on the 2nd Wednesday", "2024-07-10"),
            ("every January on the 15th", "2025-01-15"),
            ("every February on the last", "2024-02-29"),
            ("every April and December on the 1st and 24th", "2024-04-01"),
            ("every year", "2025-01-31"),
        ] {
            let rule = Rule::parse(text).unwrap();
            assert_eq!(rule.text(), text);
            assert_eq!(rule.next("2024-01-31".parse().unwrap()), Some(next.parse().unwrap()), "{text}");
        }
    }

    #[test]
    fn invalid_and_impossible_rules() {
        for text in [
            "every 0 days",
            "every 2 Mondays",
            "every day until 2026",
            "every month for 2 times",
            "every month on the 32nd",
            "every week on Funday",
        ] {
            assert!(Rule::parse(text).is_err())
        }
        assert_eq!(Rule::parse("every February on the 31st").unwrap().next("2024-01-01".parse().unwrap()), None);
    }
}
