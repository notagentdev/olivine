use olivin_core::VaultPath;

use super::*;

fn date(year: i32, month: u8, day: u8) -> Date {
    Date { year, month, day }
}

fn moment(year: i32, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> Moment {
    Moment { date: date(year, month, day), hour, minute, second }
}

/// A Thursday of a leap year, afternoon.
fn leap() -> Moment {
    moment(2024, 2, 29, 13, 5, 9)
}

/// A Sunday, midnight, in week 53 of 2020.
fn sunday() -> Moment {
    moment(2021, 1, 3, 0, 0, 0)
}

#[test]
fn every_token_on_a_thursday_in_a_leap_year() {
    let expected = [
        ("YYYY", "2024"),
        ("YY", "24"),
        ("Q", "1"),
        ("MMMM", "February"),
        ("MMM", "Feb"),
        ("MM", "02"),
        ("M", "2"),
        ("Do", "29th"),
        ("DD", "29"),
        ("D", "29"),
        ("DDDD", "060"),
        ("DDD", "60"),
        ("dddd", "Thursday"),
        ("ddd", "Thu"),
        ("dd", "Th"),
        ("d", "4"),
        ("E", "4"),
        ("WW", "09"),
        ("W", "9"),
        ("GGGG", "2024"),
        ("HH", "13"),
        ("H", "13"),
        ("hh", "01"),
        ("h", "1"),
        ("mm", "05"),
        ("m", "5"),
        ("ss", "09"),
        ("s", "9"),
        ("A", "PM"),
        ("a", "pm"),
    ];
    for (token, text) in expected {
        assert_eq!(format(&leap(), token), text, "{token}");
    }
}

#[test]
fn every_token_on_a_sunday_of_week_53() {
    let expected = [
        ("YYYY", "2021"),
        ("YY", "21"),
        ("Q", "1"),
        ("MMMM", "January"),
        ("MMM", "Jan"),
        ("MM", "01"),
        ("M", "1"),
        ("Do", "3rd"),
        ("DD", "03"),
        ("D", "3"),
        ("DDDD", "003"),
        ("DDD", "3"),
        ("dddd", "Sunday"),
        ("ddd", "Sun"),
        ("dd", "Su"),
        ("d", "0"),
        ("E", "7"),
        ("WW", "53"),
        ("W", "53"),
        ("GGGG", "2020"),
        ("HH", "00"),
        ("H", "0"),
        ("hh", "12"),
        ("h", "12"),
        ("mm", "00"),
        ("ss", "00"),
        ("A", "AM"),
        ("a", "am"),
    ];
    for (token, text) in expected {
        assert_eq!(format(&sunday(), token), text, "{token}");
    }
}

#[test]
fn text_in_brackets_and_other_characters_are_written_as_they_are() {
    assert_eq!(format(&leap(), "[at] HH:mm"), "at 13:05");
    assert_eq!(format(&leap(), "[YYYY]"), "YYYY");
    assert_eq!(format(&leap(), "[open"), "[open");
    assert_eq!(format(&leap(), "YYYY/MM/DD - x"), "2024/02/29 - x");
    assert_eq!(format(&leap(), ""), "");
    assert_eq!(format(&leap(), "dddd, MMMM Do YYYY [at] h:mm a"), "Thursday, February 29th 2024 at 1:05 pm");
    assert_eq!(format(&leap(), "ünï YYYY"), "ünï 2024");
}

#[test]
fn ordinals() {
    let ordinal = |day| format(&moment(2024, 1, day, 0, 0, 0), "Do");
    let all: Vec<_> = [1, 2, 3, 4, 11, 12, 13, 21, 22, 23, 30, 31].into_iter().map(ordinal).collect();
    assert_eq!(all, ["1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "23rd", "30th", "31st"]);
}

#[test]
fn format_of_a_date_that_does_not_exist_does_not_panic() {
    for date in [date(2023, 13, 1), date(2023, 0, 0), date(2023, 2, 30), date(-5, 255, 255), date(i32::MIN, 1, 1)] {
        let text = format(
            &Moment { date, hour: 99, minute: 99, second: 99 },
            "YYYY YY Q MMMM MMM MM M Do DD D DDDD DDD dddd ddd dd d E WW W GGGG hh h A",
        );
        assert!(!text.is_empty());
    }
}

#[test]
fn parse_reads_what_format_wrote() {
    assert_eq!(parse_date("2024-02-29", "YYYY-MM-DD"), Some(date(2024, 2, 29)));
    assert_eq!(parse_date("29.02.2024", "DD.MM.YYYY"), Some(date(2024, 2, 29)));
    assert_eq!(parse_date("2024-2-9", "YYYY-M-D"), Some(date(2024, 2, 9)));
    assert_eq!(parse_date("2024-12-31", "YYYY-M-D"), Some(date(2024, 12, 31)));
    assert_eq!(parse_date("2024 at 02", "YYYY [at] MM"), None, "no day");
    assert_eq!(parse_date("2024-02-09 on", "YYYY-MM-DD[ at]"), None);
    assert_eq!(parse_date("2024-02-09 at", "YYYY-MM-DD[ at]"), Some(date(2024, 2, 9)));
    assert_eq!(parse_date("2024/02/2024-02-29", "YYYY/MM/YYYY-MM-DD"), Some(date(2024, 2, 29)));
    assert_eq!(parse_date("2024/02/2023-02-29", "YYYY/MM/YYYY-MM-DD"), None, "the year twice must agree");
    assert_eq!(parse_date("2024/02/2024-03-29", "YYYY/MM/YYYY-MM-DD"), None, "the month twice must agree");
}

#[test]
fn parse_needs_every_use_of_a_token_to_agree() {
    assert_eq!(parse_date("2024/2024-02-29", "YYYY/YYYY-MM-DD"), Some(date(2024, 2, 29)));
    assert_eq!(parse_date("2024/2023-02-28", "YYYY/YYYY-MM-DD"), None);
}

#[test]
fn parse_is_none_for_what_does_not_fit() {
    assert_eq!(parse_date("2023-02-29", "YYYY-MM-DD"), None, "not a leap year");
    assert_eq!(parse_date("2024-13-01", "YYYY-MM-DD"), None);
    assert_eq!(parse_date("2024-00-01", "YYYY-MM-DD"), None);
    assert_eq!(parse_date("2024-04-31", "YYYY-MM-DD"), None);
    assert_eq!(parse_date("2024-02-29 x", "YYYY-MM-DD"), None, "left over");
    assert_eq!(parse_date("2024-02-2", "YYYY-MM-DD"), None);
    assert_eq!(parse_date("24-02-29", "YYYY-MM-DD"), None);
    assert_eq!(parse_date("2024-02-29", "YYYY-MM-DD-"), None);
    assert_eq!(parse_date("February 2024", "MMMM YYYY"), None);
    assert_eq!(parse_date("2024-02-29", "YYYY-MMMM-DD"), None);
    assert_eq!(parse_date("", "YYYY-MM-DD"), None);
    assert_eq!(parse_date("2024-02-29", ""), None);
    assert_eq!(parse_date("２０２４-02-29", "YYYY-MM-DD"), None);
}

#[test]
fn weekday_and_plus_days() {
    assert_eq!(date(2024, 2, 29).weekday(), 4);
    assert_eq!(date(1970, 1, 1).weekday(), 4);
    assert_eq!(date(2021, 1, 3).weekday(), 7);
    assert_eq!(date(2024, 1, 1).weekday(), 1);
    assert_eq!(date(2024, 1, 31).plus_days(1), date(2024, 2, 1));
    assert_eq!(date(2023, 12, 31).plus_days(1), date(2024, 1, 1));
    assert_eq!(date(2024, 2, 28).plus_days(1), date(2024, 2, 29));
    assert_eq!(date(2024, 2, 29).plus_days(1), date(2024, 3, 1));
    assert_eq!(date(2023, 2, 28).plus_days(1), date(2023, 3, 1));
    assert_eq!(date(2024, 3, 1).plus_days(-1), date(2024, 2, 29));
    assert_eq!(date(2024, 1, 1).plus_days(-1), date(2023, 12, 31));
    assert_eq!(date(2024, 1, 1).plus_days(-365), date(2023, 1, 1));
    assert_eq!(date(2024, 1, 1).plus_days(366), date(2025, 1, 1));
    assert_eq!(date(2024, 5, 5).plus_days(0), date(2024, 5, 5));
    assert_eq!(date(2000, 1, 1).plus_days(-1), date(1999, 12, 31));
}

#[test]
fn every_day_from_1970_to_2100_is_followed_by_the_next_one() {
    let mut day = date(1970, 1, 1);
    let mut weekday = day.weekday();
    while day < date(2100, 12, 31) {
        let next = day.plus_days(1);
        let exists = (1..=12).contains(&next.month) && next.day >= 1;
        assert!(exists && next > day, "{day:?} -> {next:?}");
        assert_eq!(next.weekday(), weekday % 7 + 1, "{next:?}");
        assert!(next.day == day.day + 1 || next.day == 1, "{day:?} -> {next:?}");
        assert_eq!(next.plus_days(-1), day);
        // What format writes parse_date reads back.
        assert_eq!(
            parse_date(&format(&Moment { date: next, hour: 0, minute: 0, second: 0 }, "YYYY-MM-DD"), "YYYY-MM-DD"),
            Some(next)
        );
        day = next;
        weekday = day.weekday();
    }
    assert_eq!(day, date(2100, 12, 31));
}

#[test]
fn moment_at_is_the_local_time_of_that_second() {
    use std::time::{SystemTime, UNIX_EPOCH};

    // Second 0 is 1970-01-01 in UTC, a day earlier or later only for a local offset.
    let epoch = moment_at(0);
    assert!(epoch.date.year == 1970 || epoch.date.year == 1969, "{epoch:?}");

    // A fixed-width timestamp is in the order of its moments as text.
    let before = format(&now(), "YYYY-MM-DD HH:mm:ss");
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    let after = format(&now(), "YYYY-MM-DD HH:mm:ss");
    let at = format(&moment_at(seconds), "YYYY-MM-DD HH:mm:ss");
    assert!(before <= at && at <= after, "{at} is not within {before} and {after}");

    // An instant `chrono` cannot hold is second 0.
    assert_eq!(moment_at(u64::MAX), epoch);
}

#[test]
fn now_is_a_date_that_format_and_parse_take_round() {
    let now = now();
    let text = format(&now, "YYYY-MM-DD");
    assert_eq!(parse_date(&text, "YYYY-MM-DD"), Some(now.date));
    assert!(now.hour < 24 && now.minute < 60 && now.second < 61);
    assert!(now.date.year >= 2024);
}

fn daily(format: &str, folder: Option<&str>) -> DailyNotes {
    DailyNotes { format: format.into(), folder: folder.and_then(VaultPath::new), ..DailyNotes::default() }
}

#[test]
fn daily_note_paths_and_back() {
    let day = date(2024, 2, 29);
    let case = |format, folder, expected: &str| {
        let daily = daily(format, folder);
        let path = daily_note_path(&daily, day).unwrap();
        assert_eq!(path.as_str(), expected);
        assert_eq!(daily_note_date(&daily, &path), Some(day), "{expected}");
    };
    case("YYYY-MM-DD", None, "2024-02-29.md");
    case("YYYY-MM-DD", Some("Daily"), "Daily/2024-02-29.md");
    case("YYYY/MM/YYYY-MM-DD", Some("Journal/Daily"), "Journal/Daily/2024/02/2024-02-29.md");
    case("YYYY/MM/DD", None, "2024/02/29.md");
    case("DD.MM.YYYY", Some("D"), "D/29.02.2024.md");
}

#[test]
fn daily_note_date_is_none_for_other_paths() {
    let daily = daily("YYYY-MM-DD", Some("Daily"));
    for path in [
        "2024-02-29.md",
        "Other/2024-02-29.md",
        "Daily/2024-02-29.txt",
        "Daily/notes.md",
        "Daily2/2024-02-29.md",
        "Daily/sub/2024-02-29.md",
        "Daily",
    ] {
        assert_eq!(daily_note_date(&daily, &VaultPath::new(path).unwrap()), None, "{path}");
    }
    assert_eq!(daily_note_path(&self::daily("../YYYY", None), date(2024, 2, 29)), None);
    assert_eq!(
        daily_note_path(&self::daily("[]", None), date(2024, 2, 29)).map(|path| path.to_string()),
        Some(".md".into())
    );
}

fn templates() -> Templates {
    Templates { folder: None, date_format: "YYYY-MM-DD".into(), time_format: "HH:mm".into() }
}

#[test]
fn fill_writes_each_variable() {
    let fill = |text: &str| fill(text, "My note", &leap(), &templates());
    assert_eq!(fill("# {{title}}"), "# My note");
    assert_eq!(fill("{{date}}"), "2024-02-29");
    assert_eq!(fill("{{time}}"), "13:05");
    assert_eq!(fill("{{date:dddd, MMMM Do}}"), "Thursday, February 29th");
    assert_eq!(fill("{{time:h:mm a}}"), "1:05 pm");
    assert_eq!(fill("{{time:YYYY-MM-DD HH:mm:ss}}"), "2024-02-29 13:05:09");
    assert_eq!(fill("{{ date }} and {{  title  }} and {{ time : HH }}"), "2024-02-29 and My note and 13");
    assert_eq!(fill("{{DATE}} {{Title}} {{Time:HH}}"), "2024-02-29 My note 13");
    assert_eq!(fill("{{date}}{{date}}"), "2024-02-292024-02-29");
}

#[test]
fn fill_uses_the_formats_of_the_settings() {
    let templates = Templates { folder: None, date_format: "DD.MM.YYYY".into(), time_format: "h:mm a".into() };
    assert_eq!(fill("{{date}} {{time}} {{date:YYYY}}", "t", &leap(), &templates), "29.02.2024 1:05 pm 2024");
}

#[test]
fn fill_keeps_everything_else_byte_for_byte() {
    for text in [
        "{{other}}",
        "{",
        "{{",
        "}}",
        "{{date",
        "a { b } c",
        "{{title:x}}",
        "{{{title}}",
        "{{ {{date}}",
        "ünï {{x}} ü",
        "",
        "{date}",
    ] {
        let filled = fill(text, "T", &leap(), &templates());
        let expected = match text {
            "{{ {{date}}" => "{{ 2024-02-29",
            _ => text,
        };
        assert_eq!(filled, expected, "{text:?}");
    }
    assert_eq!(fill("{{title}} {{title}}", "{{date}}", &leap(), &templates()), "{{date}} {{date}}");
}
