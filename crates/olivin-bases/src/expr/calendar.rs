use olivin_vault::{Date, Moment, days_in_month, format, parse_date};

use super::Value;

const DAY: i64 = 86_400_000;
const MONTH_DAYS: f64 = 30.0;

#[derive(Clone, Copy, Debug)]
pub struct DateValue {
    pub moment: Moment,
    pub has_time: bool,
    pub millisecond: u16,
}

impl DateValue {
    pub fn from_moment(moment: Moment) -> Self {
        Self { moment, has_time: true, millisecond: 0 }
    }

    pub fn midnight(date: Date) -> Self {
        Self { moment: Moment { date, hour: 0, minute: 0, second: 0 }, has_time: false, millisecond: 0 }
    }

    pub(super) fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let (calendar, time) = text.split_once([' ', 'T']).map_or((text, None), |(date, time)| (date, Some(time)));
        let date = parse_date(calendar, "YYYY-MM-DD")?;
        let Some(time) = time else { return Some(Self::midnight(date)) };
        let mut parts = time.split(':');
        let hour = clock_part(parts.next()?, 23)?;
        let minute = clock_part(parts.next()?, 59)?;
        let mut second = 0;
        let mut millisecond = 0;
        if let Some(seconds) = parts.next() {
            let (whole, fraction) = seconds.split_once('.').map_or((seconds, None), |(a, b)| (a, Some(b)));
            second = clock_part(whole, 59)?;
            if let Some(fraction) = fraction {
                if !(1..=3).contains(&fraction.len()) || !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
                    return None;
                }
                millisecond = fraction.parse::<u16>().ok()? * 10u16.pow((3 - fraction.len()) as u32);
            }
        }
        if parts.next().is_some() {
            return None;
        }
        Some(Self { moment: Moment { date, hour, minute, second }, has_time: true, millisecond })
    }

    pub(super) fn milliseconds(self) -> i128 {
        i128::from(self.moment.date.days()) * i128::from(DAY) + i128::from(self.clock_milliseconds())
    }

    fn clock_milliseconds(self) -> i64 {
        let Moment { hour, minute, second, .. } = self.moment;
        (i64::from(hour) * 3600 + i64::from(minute) * 60 + i64::from(second)) * 1000 + i64::from(self.millisecond)
    }

    pub(super) fn add(self, duration: Duration) -> Option<Self> {
        let date = self.moment.date;
        let months = i64::from(date.year) * 12 + i64::from(date.month) - 1;
        let whole_months = months.checked_add(duration.months.trunc() as i64)?;
        let year = i32::try_from(whole_months.div_euclid(12)).ok()?;
        let month = (whole_months.rem_euclid(12) + 1) as u8;
        let day = date.day.min(days_in_month(year, month));
        let date = Date { year, month, day };
        // Calendar months clamp at the last day. A fraction uses a 30-day month.
        let shift = duration.milliseconds + duration.months.fract() * MONTH_DAYS * DAY as f64;
        let clock = self.clock_milliseconds().checked_add(shift.round() as i64)?;
        let days = i32::try_from(clock.div_euclid(DAY)).ok()?;
        let moment_days = date.days() + i64::from(days);
        if !(Date { year: i32::MIN, month: 1, day: 1 }.days()..=Date { year: i32::MAX, month: 12, day: 31 }.days())
            .contains(&moment_days)
        {
            return None;
        }
        let clock = clock.rem_euclid(DAY);
        Some(Self {
            moment: Moment {
                date: date.plus_days(days),
                hour: (clock / 3_600_000) as u8,
                minute: (clock / 60_000 % 60) as u8,
                second: (clock / 1000 % 60) as u8,
            },
            has_time: self.has_time || clock != 0 || shift % DAY as f64 != 0.0,
            millisecond: (clock % 1000) as u16,
        })
    }

    pub(super) fn field(self, name: &str) -> Option<Value> {
        let Date { year, month, day } = self.moment.date;
        let Moment { hour, minute, second, .. } = self.moment;
        Some(Value::Number(match name {
            "year" => f64::from(year),
            "month" => f64::from(month),
            "day" => f64::from(day),
            "hour" => f64::from(hour),
            "minute" => f64::from(minute),
            "second" => f64::from(second),
            "millisecond" => f64::from(self.millisecond),
            _ => return None,
        }))
    }

    pub(super) fn relative(self, now: Moment) -> String {
        let delta = self.milliseconds() - Self::from_moment(now).milliseconds();
        let seconds = delta.unsigned_abs() as f64 / 1000.0;
        let (count, unit) = match seconds {
            s if s < 45.0 => return if delta > 0 { "in a few seconds" } else { "a few seconds ago" }.to_owned(),
            s if s < 90.0 => (1.0, "minute"),
            s if s < 2700.0 => (s / 60.0, "minute"),
            s if s < 5400.0 => (1.0, "hour"),
            s if s < 79_200.0 => (s / 3600.0, "hour"),
            s if s < 129_600.0 => (1.0, "day"),
            s if s < 2_246_400.0 => (s / 86_400.0, "day"),
            s if s < 3_888_000.0 => (1.0, "month"),
            s if s < 27_216_000.0 => (s / 2_592_000.0, "month"),
            s if s < 47_304_000.0 => (1.0, "year"),
            s => (s / 31_536_000.0, "year"),
        };
        let count = count.round();
        let text = if count == 1.0 {
            format!("{} {unit}", if unit == "hour" { "an" } else { "a" })
        } else {
            format!("{count} {unit}s")
        };
        if delta > 0 { format!("in {text}") } else { format!("{text} ago") }
    }

    pub(super) fn display(self) -> String {
        let mut text = format(&self.moment, if self.has_time { "YYYY-MM-DD HH:mm:ss" } else { "YYYY-MM-DD" });
        if self.millisecond != 0 {
            text.push_str(&format!(".{:03}", self.millisecond));
        }
        text
    }
}

fn clock_part(text: &str, max: u8) -> Option<u8> {
    if text.len() != 2 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|value| *value <= max)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Duration {
    pub months: f64,
    pub milliseconds: f64,
}

impl Duration {
    pub(super) fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let unit_len = text.bytes().rev().take_while(u8::is_ascii_alphabetic).count();
        let (amount, unit) = text.split_at_checked(text.len() - unit_len)?;
        let amount: f64 = amount.trim().parse().ok()?;
        let (months, milliseconds) = match unit {
            "y" | "year" | "years" => (amount * 12.0, 0.0),
            "M" | "month" | "months" => (amount, 0.0),
            "w" | "week" | "weeks" => (0.0, amount * 7.0 * DAY as f64),
            "d" | "day" | "days" => (0.0, amount * DAY as f64),
            "h" | "hour" | "hours" => (0.0, amount * 3_600_000.0),
            "m" | "minute" | "minutes" => (0.0, amount * 60_000.0),
            "s" | "second" | "seconds" => (0.0, amount * 1000.0),
            _ => return None,
        };
        Self::new(months, milliseconds)
    }

    pub(super) fn new(months: f64, milliseconds: f64) -> Option<Self> {
        (months.is_finite() && milliseconds.is_finite()).then_some(Self { months, milliseconds })
    }

    pub(super) fn scale(self, factor: f64) -> Option<Self> {
        Self::new(self.months * factor, self.milliseconds * factor)
    }

    pub(super) fn total_milliseconds(self) -> f64 {
        self.milliseconds + self.months * MONTH_DAYS * DAY as f64
    }

    pub(super) fn field(self, name: &str) -> Option<Value> {
        let scale = match name {
            "days" => DAY as f64,
            "hours" => 3_600_000.0,
            "minutes" => 60_000.0,
            "seconds" => 1000.0,
            "milliseconds" => 1.0,
            _ => return None,
        };
        Some(Value::Number(self.total_milliseconds() / scale))
    }

    pub(super) fn display(self) -> String {
        match (self.months, self.milliseconds) {
            (0.0, milliseconds) => format!("{}s", milliseconds / 1000.0),
            (months, 0.0) => format!("{months}M"),
            (months, milliseconds) => format!("{months}M {}s", milliseconds / 1000.0),
        }
    }
}
