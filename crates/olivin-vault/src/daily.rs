//! The name of the daily note of a day.

use olivin_core::VaultPath;

use crate::config::DailyNotes;
use crate::dates::{Date, Moment, format, parse_date};

/// `folder` + the day written as `format` + `.md`. A `/` in the format makes folders.
pub fn daily_note_path(daily: &DailyNotes, date: Date) -> Option<VaultPath> {
    let name = format(&Moment { date, hour: 0, minute: 0, second: 0 }, &daily.format);
    let file = format!("{name}.md");
    match &daily.folder {
        Some(folder) => folder.join(&file),
        None => VaultPath::new(&file),
    }
}

/// The day a path is the daily note of, if it is one.
pub fn daily_note_date(daily: &DailyNotes, path: &VaultPath) -> Option<Date> {
    let name = match &daily.folder {
        Some(folder) => path.as_str().strip_prefix(folder.as_str())?.strip_prefix('/')?,
        None => path.as_str(),
    };
    parse_date(name.strip_suffix(".md")?, &daily.format)
}
