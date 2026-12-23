#![cfg(test)]

use chrono::{NaiveDate, NaiveDateTime, NaiveTime, TimeDelta};
use olivin_kanban::{BoardFormat, settings::*};
use serde_json::{Value, json};

fn map(value: Value) -> Map {
    serde_json::from_value(value).unwrap()
}

fn now() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 3, 2).unwrap().and_hms_opt(14, 5, 6).unwrap()
}

#[test]
fn saved_overrides_follow_later_global_changes_without_losing_unknown_footer_data() {
    use olivin_kanban::codec::{Indent, new_board, parse, write};
    let mut board = parse(&new_board()).unwrap();
    let global = map(json!({"lane-width":320, "archive-with-date":true, "time-format":"HH:mm"}));
    let mut local = resolve(&global, &board.settings);
    local.archive_with_date = false;
    board.settings.extend(overrides(&local, &global));
    board.settings.insert("future".into(), json!({"labels":["計画", "a:b"]}));
    let saved = parse(&write(&board, Indent::Spaces)).unwrap();
    assert_eq!(saved.settings["future"], board.settings["future"]);
    assert!(!saved.settings.contains_key("lane-width"));
    let later = map(json!({"lane-width":400, "archive-with-date":true, "time-format":"h:mm A"}));
    let current = resolve(&later, &saved.settings);
    assert_eq!(current.lane_width, 400.0);
    assert_eq!(current.archive_date_format, "YYYY-MM-DD h:mm A");
    assert_eq!(current.archive_stamp(now()), None);
}

#[test]
fn list_layout_overrides_board_and_incomplete_windows_do_not_match() {
    let settings = resolve(&Map::new(), &map(json!({"kanban-plugin":"list","date-colors":[{"distance":1}]})));
    assert_eq!(overrides(&settings, &Map::new())["kanban-plugin"], "list");
    assert!(settings.date_color(now(), now()).is_none());
}

#[test]
fn defaults_need_no_footer() {
    let s = Settings::default();
    assert!(overrides(&s, &Map::new()).is_empty());
    assert_eq!(s.new_line_trigger, NewLineTrigger::ShiftEnter);
    assert_eq!(s.new_card_insertion_method, InsertionMethod::Append);
    assert_eq!(s.lane_width, 272.0);
    assert_eq!(s.kanban_plugin, BoardFormat::Board);
    assert_eq!(s.max_archive_size, -1);
    assert_eq!(s.archive_stamp(now()), None);
    assert_eq!(s.archive_date_separator, "");
    assert_eq!(s.tag_action, TagAction::Obsidian);
    assert_eq!(s.inline_metadata_position, MetadataPosition::Body);
    assert_eq!(s.date_trigger, "@");
    assert_eq!(s.time_trigger, "@@");
    assert_eq!(s.date_format, "YYYY-MM-DD");
    assert_eq!(s.time_format, "HH:mm");
    assert_eq!(s.date_display_format, s.date_format);
    assert_eq!(s.archive_date_format, "YYYY-MM-DD HH:mm");
    assert_eq!(s.date_time_display_format, s.archive_date_format);
    assert_eq!(s.date_picker_week_start, None);
    assert!(s.metadata_keys.is_empty() && s.date_colors.is_empty() && s.tag_colors.is_empty() && s.tag_sort.is_empty());
}

#[test]
fn every_stored_key_can_be_local_inherited_or_reset() {
    let mut edits = map(json!({
        "olivin-lane-wrap":true, "olivin-swimlanes":"tag", "olivin-card-colors":true, "olivin-completed-date":true
    }));
    edits.extend(map(json!({
        "show-checkboxes":true, "new-line-trigger":"enter", "new-card-insertion-method":"prepend-compact",
        "hide-card-count":true, "lane-width":350.5, "full-list-lane-width":true, "list-collapse":[false,true],
        "table-sizing":{"lane":100.5}, "kanban-plugin":"table", "max-archive-size":0, "archive-with-date":true,
        "append-archive-date":true, "archive-date-separator":"-", "archive-date-format":"ddd Do",
        "new-note-folder":"Ideas", "new-note-template":"Task.md", "move-tags":true, "tag-action":"kanban",
        "tag-sort":[{"tag":"#work"}], "tag-colors":[{"tagKey":"#work","color":"red","backgroundColor":"black"}],
        "date-trigger":"!", "time-trigger":"!!", "date-format":"D/M/YY", "time-format":"h:mm a",
        "date-display-format":"MMMM Do", "move-dates":true, "show-relative-date":true, "link-date-to-daily-note":true,
        "date-picker-week-start":0, "date-colors":[{"isToday":true,"backgroundColor":"red"}],
        "inline-metadata-position":"metadata-table", "move-task-metadata":true,
        "metadata-keys":[{"metadataKey":"due","label":"Due","shouldHideLabel":true,"containsMarkdown":true}],
        "show-add-list":false, "show-archive-all":false, "show-view-as-markdown":false,
        "show-board-settings":false, "show-search":false, "show-set-view":false
    })));
    let s = resolve(&Map::new(), &edits);
    assert_eq!(s.archive_stamp(now()).as_deref(), Some("Mon 2nd"));
    assert_eq!(s.date_time_display_format, "MMMM Do h:mm a");
    assert_eq!(overrides(&s, &Map::new()), edits);
    assert_eq!(resolve(&edits, &Map::new()), s);
    assert!(overrides(&s, &edits).is_empty());
    let mut defaults = Settings::default();
    defaults.metadata_keys.clone_from(&s.metadata_keys);
    assert_eq!(resolve(&edits, &overrides(&defaults, &edits)), defaults);
}

#[test]
fn formats_follow_storage_without_freezing_computed_defaults() {
    let global = map(json!({"time-format":"h:mm A"}));
    let board = map(json!({"date-format":"DD/MM/YYYY", "archive-with-date":true}));
    let s = resolve(&global, &board);
    assert_eq!(s.date_time_display_format, "DD/MM/YYYY h:mm A");
    assert_eq!(s.archive_stamp(now()).as_deref(), Some("02/03/2026 2:05 PM"));
    assert_eq!(overrides(&s, &global), board);
    let ignored = map(json!({"date-time-display-format":"ignored", "future":5}));
    assert_eq!(resolve(&global, &ignored), resolve(&global, &Map::new()));
}

#[test]
fn invalid_fields_fall_back_independently_and_metadata_is_additive() {
    let global = map(json!({"show-checkboxes":true,"kanban-plugin":"list","date-picker-week-start":6,
        "metadata-keys":[{"metadataKey":"x","label":"Global"},{"metadataKey":"x"}]}));
    let board = map(json!({"show-checkboxes":"no","date-picker-week-start":7,"kanban-plugin":"basic",
        "new-card-insertion-method":"prepend", "inline-metadata-position":"footer",
        "metadata-keys":[{"metadataKey":"x"},{"metadataKey":"y","label":"Local"},{"metadataKey":"y"}]}));
    let s = resolve(&global, &board);
    assert!(s.show_checkboxes);
    assert_eq!(s.date_picker_week_start, Some(6));
    assert_eq!(s.kanban_plugin, BoardFormat::Board);
    assert_eq!(s.new_card_insertion_method, InsertionMethod::Prepend);
    assert_eq!(s.inline_metadata_position, MetadataPosition::Footer);
    assert_eq!(s.metadata_keys.iter().map(|m| &m.label).collect::<Vec<_>>(), ["Global", "Local"]);
    let saved = overrides(&s, &global);
    assert_eq!(saved.get("metadata-keys"), Some(&json!([s.metadata_keys.last().unwrap()])));
    assert_eq!(resolve(&global, &saved), s);
}

#[test]
fn tags_sort_by_priority_then_text_and_use_first_color() {
    let s = resolve(
        &Map::new(),
        &map(json!({"tag-sort":[{"tag":"z"},{"tag":"#b"}],
        "tag-colors":[{"tagKey":"#z","color":"red","backgroundColor":"blue"},
                      {"tagKey":"z","color":"green","backgroundColor":"black"}]})),
    );
    let mut tags = ["#a", "#c", "#b", "#z"];
    tags.sort_by_key(|tag| s.tag_sort_key(tag));
    assert_eq!(tags, ["#z", "#b", "#a", "#c"]);
    assert_eq!(s.tag_color("z").unwrap().color, "red");
    assert!(s.tag_color("a").is_none());
}

#[test]
fn moment_tokens_round_trip_with_literals_and_ordinals() {
    let dt = now();
    for (pattern, text) in [
        ("YYYY-MM-DD", "2026-03-02"),
        ("YY/M/D", "26/3/2"),
        ("dddd, MMMM Do YYYY", "Monday, March 2nd 2026"),
        ("ddd [📅 %] D MMM YYYY", "Mon 📅 % 2 Mar 2026"),
        ("YYYYMMDD", "20260302"),
    ] {
        assert_eq!(format(dt, pattern), text);
        assert_eq!(parse_date(text, pattern), Some(dt.date()));
    }
    for (pattern, text) in
        [("HH:mm:ss", "14:05:06"), ("H:mm:ss", "14:05:06"), ("hh:mm:ss A", "02:05:06 PM"), ("h:mm:ss a", "2:05:06 pm")]
    {
        assert_eq!(format(dt, pattern), text);
        assert_eq!(parse_time(text, pattern), Some(dt.time()));
    }
    let pattern = "Do MMM YYYY [at] h:mm:ss a";
    assert_eq!(parse_datetime(&format(dt, pattern), pattern), Some(dt));
    for (day, expected) in
        [(1, "1st"), (3, "3rd"), (11, "11th"), (12, "12th"), (13, "13th"), (21, "21st"), (31, "31st")]
    {
        assert_eq!(format(NaiveDate::from_ymd_opt(2026, 3, day).unwrap().and_time(dt.time()), "Do"), expected);
    }
    assert_eq!(parse_date("69-03-02", "YY-MM-DD"), NaiveDate::from_ymd_opt(1969, 3, 2));
    assert_eq!(parse_time("12 AM", "h A"), Some(NaiveTime::MIN));
    assert_eq!(format(dt.date().and_time(NaiveTime::MIN), "H HH h a"), "0 00 12 am");
    assert!(parse_date("2026-02-29", "YYYY-MM-DD").is_none());
    assert!(parse_date("March 2th 2026", "MMMM Do YYYY").is_none());
    assert!(parse_time("12:60", "HH:mm").is_none());
    assert!(parse_time("12:05!", "HH:mm").is_none());
}

#[test]
fn relative_days_and_first_matching_date_color() {
    let s = resolve(
        &Map::new(),
        &map(json!({"date-colors":[{"isToday":true,"color":"today"},
        {"isBefore":true,"color":"past"},{"isAfter":true,"color":"future"}]})),
    );
    for (days, text, color) in [
        (-2, "2 days ago", "past"),
        (-1, "yesterday", "past"),
        (0, "today", "today"),
        (1, "tomorrow", "future"),
        (2, "in 2 days", "future"),
    ] {
        let date = now() + TimeDelta::days(days) + TimeDelta::hours(1);
        assert_eq!(relative_date(date.date(), now().date()), text);
        assert_eq!(s.date_color(date, now()).unwrap().color.as_deref(), Some(color));
    }
}

#[test]
fn date_windows_include_both_ends_and_clamp_calendar_months() {
    let now = NaiveDate::from_ymd_opt(2024, 3, 31).unwrap().and_time(now().time());
    for (unit, before, after) in [("hours", 1, 1), ("days", 24, 24), ("weeks", 168, 168), ("months", 31 * 24, 30 * 24)]
    {
        for (direction, hours, step) in [("before", -before, -1), ("after", after, 1)] {
            let s =
                resolve(&Map::new(), &map(json!({"date-colors":[{"direction":direction,"distance":1,"unit":unit}]})));
            let end = now + TimeDelta::hours(hours);
            let tick = TimeDelta::seconds(step);
            assert!(s.date_color(now, now).is_some());
            assert!(s.date_color(end, now).is_some());
            assert!(s.date_color(now - tick, now).is_none());
            assert!(s.date_color(end + tick, now).is_none());
        }
    }
}
