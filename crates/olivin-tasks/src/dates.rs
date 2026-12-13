//! Date phrases (`docs/contracts.md`, "Stage 15: tasks"). The basic body below is the orchestrator's; the query
//! worker extends `parse_day` and adds the range grammar of Q05.

use chrono::{Days, NaiveDate};

/// A day from `YYYY-MM-DD`, `today`, `tomorrow` or `yesterday` (case ignored, spaces trimmed), relative to `today`.
pub fn parse_day(text: &str, today: NaiveDate) -> Option<NaiveDate> {
    let text = text.trim().to_lowercase();
    match text.as_str() {
        "today" => Some(today),
        "tomorrow" => today.checked_add_days(Days::new(1)),
        "yesterday" => today.checked_sub_days(Days::new(1)),
        _ => NaiveDate::parse_from_str(&text, "%Y-%m-%d").ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_iso_days_and_the_three_words() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 13).unwrap();
        assert_eq!(parse_day("2026-01-02", today), NaiveDate::from_ymd_opt(2026, 1, 2));
        assert_eq!(parse_day(" Tomorrow ", today), NaiveDate::from_ymd_opt(2026, 12, 14));
        assert_eq!(parse_day("yesterday", today), NaiveDate::from_ymd_opt(2026, 12, 12));
        assert_eq!(parse_day("someday", today), None);
    }
}
