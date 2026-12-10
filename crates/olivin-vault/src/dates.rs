//! Dates and times as Obsidian's settings write them: Moment.js format tokens.
//! All arithmetic is our own and pure; only [`now`] asks the system.

use chrono::{DateTime, Datelike, Local, TimeZone, Timelike};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub date: Date,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

/// The local time of this computer.
pub fn now() -> Moment {
    moment_of(&Local::now())
}

/// Second 0 in UTC, the last resort when the local time of an instant cannot be computed.
const EPOCH: Moment = Moment { date: Date { year: 1970, month: 1, day: 1 }, hour: 0, minute: 0, second: 0 };

/// The local time of this computer at `seconds` since the Unix epoch, and the
/// moment of second 0 for an instant `chrono` cannot hold.
pub fn moment_at(seconds: u64) -> Moment {
    let at = |seconds: i64| Local.timestamp_opt(seconds, 0).single().map(|time| moment_of(&time));
    i64::try_from(seconds).ok().and_then(at).or_else(|| at(0)).unwrap_or(EPOCH)
}

fn moment_of(time: &DateTime<Local>) -> Moment {
    Moment {
        date: Date { year: time.year(), month: time.month() as u8, day: time.day() as u8 },
        hour: time.hour() as u8,
        minute: time.minute() as u8,
        second: time.second() as u8,
    }
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// Longest first, so the first token that matches is the longest one.
const TOKENS: [&str; 30] = [
    "YYYY", "GGGG", "MMMM", "DDDD", "dddd", "YY", "MMM", "Do", "DDD", "ddd", "MM", "DD", "dd", "WW", "HH", "hh", "mm",
    "ss", "Q", "M", "D", "d", "E", "W", "H", "h", "m", "s", "A", "a",
];

enum Piece {
    Token(&'static str),
    Text(String),
}

/// Splits a pattern into tokens and text; `[text]` is text without its brackets.
fn pieces(pattern: &str) -> Vec<Piece> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(&c) = chars.get(at) {
        let rest = chars.get(at..).unwrap_or_default();
        if c == '['
            && let Some(close) = rest.iter().position(|&c| c == ']')
        {
            out.push(Piece::Text(rest.iter().take(close).skip(1).collect()));
            at += close + 1;
        } else if let Some(token) =
            TOKENS.iter().find(|token| token.chars().zip(rest).filter(|(a, b)| a == *b).count() == token.len())
        {
            out.push(Piece::Token(token));
            at += token.len();
        } else {
            out.push(Piece::Text(c.to_string()));
            at += 1;
        }
    }
    out
}

/// Days since 1970-01-01 of a civil date; total, also for a date that does not exist.
fn days_from_civil(year: i32, month: u8, day: u8) -> i64 {
    let year = i64::from(year) - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let month_index = (i64::from(month) + 9) % 12;
    let day_of_year = (153 * month_index + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn civil_from_days(days: i64) -> Date {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    Date { year: i32::try_from(year).unwrap_or(i32::MAX), month: month as u8, day: day as u8 }
}

fn is_leap(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

/// The number of days in a month of the given Gregorian year.
pub fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

impl Date {
    /// Days since 1970-01-01.
    pub fn days(self) -> i64 {
        days_from_civil(self.year, self.month, self.day)
    }

    /// 1 Monday … 7 Sunday.
    pub fn weekday(self) -> u8 {
        ((self.days() + 3).rem_euclid(7) + 1) as u8
    }

    pub fn plus_days(self, days: i32) -> Date {
        civil_from_days(self.days() + i64::from(days))
    }

    fn day_of_year(self) -> i64 {
        self.days() - days_from_civil(self.year, 1, 1) + 1
    }

    /// The ISO week year and week: the week belongs to the year of its Thursday.
    fn iso_week(self) -> (i32, i64) {
        let thursday = self.plus_days(4 - i32::from(self.weekday()));
        (thursday.year, (thursday.day_of_year() - 1) / 7 + 1)
    }
}

/// Writes `moment` as `pattern` says. Month and day names are English.
pub fn format(moment: &Moment, pattern: &str) -> String {
    let Moment { date, hour, minute, second } = *moment;
    let weekday = date.weekday();
    let day_name = WEEKDAYS.get(usize::from(weekday) - 1).copied().unwrap_or_default();
    let month_name = MONTHS.get(usize::from(date.month).wrapping_sub(1)).copied().unwrap_or_default();
    let short = |name: &str| name.chars().take(3).collect::<String>();
    let clock12 = if hour % 12 == 0 { 12 } else { hour % 12 };
    let mut out = String::new();
    for piece in pieces(pattern) {
        let text = match piece {
            Piece::Text(text) => text,
            Piece::Token(token) => match token {
                "YYYY" => format!("{:04}", date.year),
                "YY" => format!("{:02}", date.year.rem_euclid(100)),
                "Q" => ((date.month.saturating_sub(1)) / 3 + 1).to_string(),
                "MMMM" => month_name.to_string(),
                "MMM" => short(month_name),
                "MM" => format!("{:02}", date.month),
                "M" => date.month.to_string(),
                "Do" => format!("{}{}", date.day, ordinal(date.day)),
                "DD" => format!("{:02}", date.day),
                "D" => date.day.to_string(),
                "DDDD" => format!("{:03}", date.day_of_year()),
                "DDD" => date.day_of_year().to_string(),
                "dddd" => day_name.to_string(),
                "ddd" => short(day_name),
                "dd" => day_name.chars().take(2).collect(),
                "d" => (weekday % 7).to_string(),
                "E" => weekday.to_string(),
                "WW" => format!("{:02}", date.iso_week().1),
                "W" => date.iso_week().1.to_string(),
                "GGGG" => format!("{:04}", date.iso_week().0),
                "HH" => format!("{hour:02}"),
                "H" => hour.to_string(),
                "hh" => format!("{clock12:02}"),
                "h" => clock12.to_string(),
                "mm" => format!("{minute:02}"),
                "m" => minute.to_string(),
                "ss" => format!("{second:02}"),
                "s" => second.to_string(),
                "A" => (if hour < 12 { "AM" } else { "PM" }).to_string(),
                _ => (if hour < 12 { "am" } else { "pm" }).to_string(),
            },
        };
        out.push_str(&text);
    }
    out
}

fn ordinal(day: u8) -> &'static str {
    match (day % 10, day % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    }
}

/// The reverse of [`format`] for the tokens `YYYY MM M DD D` and literal text.
/// `None` for another token, text that does not fit or is not used up, a
/// pattern that lacks the year, month or day, or a date that does not exist.
pub fn parse_date(text: &str, pattern: &str) -> Option<Date> {
    let mut rest = text;
    let (mut year, mut month, mut day) = (None, None, None);
    for piece in pieces(pattern) {
        match piece {
            Piece::Text(literal) => rest = rest.strip_prefix(literal.as_str())?,
            Piece::Token(token) => {
                let (digits, slot) = match token {
                    "YYYY" => (4, &mut year),
                    "MM" => (2, &mut month),
                    "DD" => (2, &mut day),
                    "M" => (1, &mut month),
                    "D" => (1, &mut day),
                    _ => return None,
                };
                // `M` and `D` take a second digit when there is one.
                let most = if digits == 1 { 2 } else { digits };
                let used = rest.bytes().take(most).take_while(u8::is_ascii_digit).count();
                if used < digits {
                    return None;
                }
                let (number, tail) = rest.split_at_checked(used)?;
                let number: i32 = number.parse().ok()?;
                if slot.is_some_and(|earlier| earlier != number) {
                    return None;
                }
                *slot = Some(number);
                rest = tail;
            }
        }
    }
    if !rest.is_empty() {
        return None;
    }
    let (year, month, day) = (year?, u8::try_from(month?).ok()?, u8::try_from(day?).ok()?);
    ((1..=12).contains(&month) && (1..=days_in_month(year, month)).contains(&day)).then_some(Date { year, month, day })
}
