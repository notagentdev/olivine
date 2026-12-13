//! Effective Kanban settings and the per-board differences stored in the footer.

use std::collections::{BTreeMap, HashSet};

use chrono::format::{Item, Parsed, StrftimeItems, parse_and_remainder};
use chrono::{Datelike, Months, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::BoardFormat;

pub type Map = serde_json::Map<String, Value>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NewLineTrigger {
    ShiftEnter,
    Enter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InsertionMethod {
    Append,
    Prepend,
    PrependCompact,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Swimlanes {
    None,
    Tag,
    Priority,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TagAction {
    Obsidian,
    Kanban,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MetadataPosition {
    Body,
    Footer,
    MetadataTable,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MetadataKey {
    pub metadata_key: String,
    pub label: String,
    pub should_hide_label: bool,
    pub contains_markdown: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagSort {
    pub tag: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagColor {
    pub tag_key: String,
    pub color: String,
    pub background_color: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Unit {
    Hours,
    Days,
    Weeks,
    Months,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Before,
    After,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DateColor {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub is_today: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub is_before: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub is_after: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distance: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<Unit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<String>,
}

fn read<T: DeserializeOwned>(map: &Map, key: &str) -> Option<T> {
    T::deserialize(map.get(key)?).ok()
}

fn metadata(map: &Map) -> Vec<MetadataKey> {
    read(map, "metadata-keys").unwrap_or_default()
}

fn week_start(map: &Map) -> Option<Option<u8>> {
    match map.get("date-picker-week-start")? {
        Value::String(s) if s == "default" => Some(None),
        n => u8::deserialize(n).ok().filter(|day| *day <= 6).map(Some),
    }
}

fn layout(map: &Map) -> Option<BoardFormat> {
    Some(match map.get("kanban-plugin")?.as_str()? {
        "list" => BoardFormat::List,
        "table" => BoardFormat::Table,
        _ => BoardFormat::Board,
    })
}

// Keep the names, types and defaults in one list for both directions. Later defaults
// can depend on earlier fields (e.g. a board's storage format changes its display format).
macro_rules! settings {
    ($($key:literal => $field:ident: $ty:ty = $default:expr;)+ display: $display:expr;) => {
        #[derive(Clone, Debug, PartialEq)]
        pub struct Settings {
            $(pub $field: $ty,)+
            pub kanban_plugin: BoardFormat,
            pub date_picker_week_start: Option<u8>,
            pub metadata_keys: Vec<MetadataKey>,
            pub date_time_display_format: String,
        }

        pub fn resolve(global: &Map, board: &Map) -> Settings {
            $(let $field: $ty = read(board, $key).or_else(|| read(global, $key)).unwrap_or_else(|| $default);)+
            let mut seen = HashSet::new();
            let metadata_keys = metadata(global).into_iter().chain(metadata(board))
                .filter(|entry| seen.insert(entry.metadata_key.clone())).collect();
            Settings {
                kanban_plugin: layout(board).or_else(|| layout(global)).unwrap_or_default(),
                date_picker_week_start: week_start(board).or_else(|| week_start(global)).flatten(),
                metadata_keys,
                date_time_display_format: $display,
                $($field,)+
            }
        }

        /// The caller merges these known differences with any unknown footer keys.
        pub fn overrides(settings: &Settings, global: &Map) -> Map {
            let mut result = Map::new();
            $(let $field = &settings.$field;
            if *$field != read::<$ty>(global, $key).unwrap_or_else(|| $default)
                && let Ok(value) = serde_json::to_value($field) {
                result.insert($key.into(), value);
            })+
            if settings.kanban_plugin != layout(global).unwrap_or_default() {
                let name = match settings.kanban_plugin {
                    BoardFormat::Board => "board",
                    BoardFormat::List => "list",
                    BoardFormat::Table => "table",
                };
                result.insert("kanban-plugin".into(), name.into());
            }
            if settings.date_picker_week_start != week_start(global).flatten() {
                let value = settings.date_picker_week_start.map_or_else(|| "default".into(), Value::from);
                result.insert("date-picker-week-start".into(), value);
            }
            let mut seen: HashSet<_> = metadata(global).into_iter().map(|entry| entry.metadata_key).collect();
            let extra: Vec<_> = settings.metadata_keys.iter().filter(|entry| seen.insert(entry.metadata_key.clone())).collect();
            if !extra.is_empty() && let Ok(value) = serde_json::to_value(extra) {
                result.insert("metadata-keys".into(), value);
            }
            result
        }
    };
}

settings! {
    "olivin-lane-wrap" => lane_wrap: bool = false;
    "olivin-swimlanes" => swimlanes: Swimlanes = Swimlanes::None;
    "olivin-card-colors" => card_colors: bool = false;
    "olivin-completed-date" => completed_date: bool = false;
    "show-checkboxes" => show_checkboxes: bool = false;
    "new-line-trigger" => new_line_trigger: NewLineTrigger = NewLineTrigger::ShiftEnter;
    "new-card-insertion-method" => new_card_insertion_method: InsertionMethod = InsertionMethod::Append;
    "hide-card-count" => hide_card_count: bool = false;
    "lane-width" => lane_width: f64 = 272.0;
    "full-list-lane-width" => full_list_lane_width: bool = false;
    "list-collapse" => list_collapse: Vec<bool> = Vec::new();
    "table-sizing" => table_sizing: BTreeMap<String, f64> = BTreeMap::new();
    "max-archive-size" => max_archive_size: i64 = -1;
    "archive-with-date" => archive_with_date: bool = false;
    "append-archive-date" => append_archive_date: bool = false;
    "archive-date-separator" => archive_date_separator: String = String::new();
    "new-note-folder" => new_note_folder: String = String::new();
    "new-note-template" => new_note_template: String = String::new();
    "move-tags" => move_tags: bool = false;
    "tag-action" => tag_action: TagAction = TagAction::Obsidian;
    "tag-sort" => tag_sort: Vec<TagSort> = Vec::new();
    "tag-colors" => tag_colors: Vec<TagColor> = Vec::new();
    "date-trigger" => date_trigger: String = "@".into();
    "time-trigger" => time_trigger: String = "@@".into();
    "date-format" => date_format: String = "YYYY-MM-DD".into();
    "time-format" => time_format: String = "HH:mm".into();
    "archive-date-format" => archive_date_format: String = format!("{date_format} {time_format}");
    "date-display-format" => date_display_format: String = date_format.clone();
    "move-dates" => move_dates: bool = false;
    "show-relative-date" => show_relative_date: bool = false;
    "link-date-to-daily-note" => link_date_to_daily_note: bool = false;
    "date-colors" => date_colors: Vec<DateColor> = Vec::new();
    "inline-metadata-position" => inline_metadata_position: MetadataPosition = MetadataPosition::Body;
    "move-task-metadata" => move_task_metadata: bool = false;
    "show-add-list" => show_add_list: bool = true;
    "show-archive-all" => show_archive_all: bool = true;
    "show-view-as-markdown" => show_view_as_markdown: bool = true;
    "show-board-settings" => show_board_settings: bool = true;
    "show-search" => show_search: bool = true;
    "show-set-view" => show_set_view: bool = true;
    display: format!("{date_display_format} {time_format}");
}

impl Default for Settings {
    fn default() -> Self {
        resolve(&Map::new(), &Map::new())
    }
}

impl Settings {
    /// A tag with a configured priority sorts before every unlisted tag.
    pub fn tag_sort_key<'a>(&self, tag: &'a str) -> (usize, &'a str) {
        let text = tag.trim_start_matches('#');
        let rank = self.tag_sort.iter().position(|rule| rule.tag.trim_start_matches('#') == text);
        (rank.unwrap_or(self.tag_sort.len()), text)
    }

    pub fn tag_color(&self, tag: &str) -> Option<&TagColor> {
        let text = tag.trim_start_matches('#');
        self.tag_colors.iter().find(|rule| rule.tag_key.trim_start_matches('#') == text)
    }

    pub fn date_color(&self, date: NaiveDateTime, now: NaiveDateTime) -> Option<&DateColor> {
        self.date_colors.iter().find(|rule| rule.matches(date, now))
    }

    pub fn archive_stamp(&self, now: NaiveDateTime) -> Option<String> {
        self.archive_with_date.then(|| format(now, &self.archive_date_format))
    }
}

impl DateColor {
    fn matches(&self, date: NaiveDateTime, now: NaiveDateTime) -> bool {
        if self.is_today || self.is_before || self.is_after {
            return (self.is_today && date.date() == now.date())
                || (self.is_before && date < now)
                || (self.is_after && date > now);
        }
        let (Some(distance), Some(unit), Some(direction)) = (self.distance, self.unit, self.direction) else {
            return false;
        };
        let before = direction == Direction::Before;
        if (before && date > now) || (!before && date < now) {
            return false;
        }
        let delta = if before { now - date } else { date - now };
        let count = i64::from(distance);
        match unit {
            Unit::Hours => delta <= TimeDelta::hours(count),
            Unit::Days => delta <= TimeDelta::days(count),
            Unit::Weeks => delta <= TimeDelta::weeks(count),
            Unit::Months if before => now.checked_sub_months(Months::new(distance)).is_none_or(|start| date >= start),
            Unit::Months => now.checked_add_months(Months::new(distance)).is_none_or(|end| date <= end),
        }
    }
}

pub fn relative_date(date: NaiveDate, today: NaiveDate) -> String {
    match (date - today).num_days() {
        -1 => "yesterday".into(),
        0 => "today".into(),
        1 => "tomorrow".into(),
        days if days < 0 => format!("{} days ago", -days),
        days => format!("in {days} days"),
    }
}

// Match longer tokens before their prefixes. Only these directives reach chrono;
// other characters (including percent signs) and [bracketed text] are literal.
const TOKENS: &[(&str, &str)] = &[
    ("YYYY", "%Y"),
    ("YY", "%y"),
    ("MMMM", "%B"),
    ("MMM", "%b"),
    ("MM", "%m"),
    ("M", "%-m"),
    ("DD", "%d"),
    ("Do", "%-d"),
    ("D", "%-d"),
    ("dddd", "%A"),
    ("ddd", "%a"),
    ("HH", "%H"),
    ("H", "%-H"),
    ("hh", "%I"),
    ("h", "%-I"),
    ("mm", "%M"),
    ("ss", "%S"),
    ("A", "%p"),
    ("a", "%P"),
];

fn items(mut pattern: &str) -> impl Iterator<Item = (Item<'_>, bool)> {
    std::iter::from_fn(move || {
        if let Some((text, rest)) = pattern.strip_prefix('[').and_then(|s| s.split_once(']')) {
            pattern = rest;
            return Some((Item::Literal(text), false));
        }
        for &(token, directive) in TOKENS {
            if let Some(rest) = pattern.strip_prefix(token) {
                pattern = rest;
                return Some((StrftimeItems::new(directive).next()?, token == "Do"));
            }
        }
        let (text, rest) = pattern.split_at_checked(pattern.chars().next()?.len_utf8())?;
        pattern = rest;
        Some((Item::Literal(text), false))
    })
}

fn suffix(day: u32) -> &'static str {
    match day {
        1 | 21 | 31 => "st",
        2 | 22 => "nd",
        3 | 23 => "rd",
        _ => "th",
    }
}

/// Format a local date and time with a Moment-style pattern (English names).
pub fn format(moment: NaiveDateTime, pattern: &str) -> String {
    let mut fields = Vec::new();
    for (item, ordinal) in items(pattern) {
        fields.push(item);
        if ordinal {
            fields.push(Item::Literal(suffix(moment.day())));
        }
    }
    moment.format_with_items(fields.iter()).to_string()
}

fn parse(mut text: &str, pattern: &str) -> Option<Parsed> {
    let mut parsed = Parsed::new();
    for (item, ordinal) in items(pattern) {
        text = parse_and_remainder(&mut parsed, text, std::iter::once(item)).ok()?;
        if ordinal {
            text = text.strip_prefix(suffix(parsed.day()?))?;
        }
    }
    // Moment's two-digit year pivot is 68 rather than chrono's 69.
    if parsed.year().is_none() && parsed.year_mod_100() == Some(69) {
        parsed.set_year(1969).ok()?;
    }
    text.is_empty().then_some(parsed)
}

pub fn parse_date(text: &str, pattern: &str) -> Option<NaiveDate> {
    parse(text, pattern)?.to_naive_date().ok()
}

pub fn parse_time(text: &str, pattern: &str) -> Option<NaiveTime> {
    let mut parsed = parse(text, pattern)?;
    if parsed.minute().is_none() {
        parsed.set_minute(0).ok()?;
    }
    parsed.to_naive_time().ok()
}

pub fn parse_datetime(text: &str, pattern: &str) -> Option<NaiveDateTime> {
    parse(text, pattern)?.to_naive_datetime_with_offset(0).ok()
}
