//! Time blocks in the front matter of a daily note, under `timeblocks`, in the form TaskNotes writes (H07): `id`,
//! `title`, `startTime` and `endTime` as `HH:MM` of the note's day, `attachments`, `color`, `description`. An end of
//! `00:00` (or `24:00`) after a later start is the next midnight.
use crate::{notes, time::TimeBlock};
use chrono::{DateTime, NaiveDate, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use serde_json::{Map, Value};

pub const KEY: &str = "timeblocks";

fn local(day: NaiveDate, time: NaiveTime, zone: Tz) -> Option<DateTime<Utc>> {
    zone.from_local_datetime(&day.and_time(time)).earliest().map(|t| t.to_utc())
}

fn clock(value: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(value, "%H:%M").ok()
}

/// The blocks of the front matter `yaml` of the daily note of `day`. An entry TaskNotes would not take is left out.
pub fn read(yaml: &str, day: NaiveDate, zone: Tz) -> Vec<TimeBlock> {
    let Some(Value::Array(items)) = notes::property(yaml, KEY) else { return vec![] };
    items.iter().filter_map(|item| decode(item.as_object()?, day, zone)).collect()
}

fn decode(o: &Map<String, Value>, day: NaiveDate, zone: Tz) -> Option<TimeBlock> {
    let text = |k: &str| o.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
    let (start_raw, end_raw) = (text("startTime")?, text("endTime")?);
    let start_time = clock(&start_raw)?;
    let next_midnight = end_raw == "24:00" || end_raw == "00:00" && start_time > NaiveTime::MIN;
    let (end_day, end_time) = if next_midnight { (day.succ_opt()?, NaiveTime::MIN) } else { (day, clock(&end_raw)?) };
    let start = local(day, start_time, zone)?;
    let end = local(end_day, end_time, zone)?;
    let tasks = match o.get("attachments") {
        None | Some(Value::Null) => vec![],
        Some(Value::Array(items)) => items
            .iter()
            .map(|v| v.as_str().filter(|s| !s.trim().is_empty()).map(str::to_owned))
            .collect::<Option<_>>()?,
        Some(_) => return None,
    };
    (end > start)
        .then(|| TimeBlock {
            id: text("id").unwrap_or_default(),
            title: text("title").unwrap_or_default(),
            start,
            end,
            tasks,
            color: text("color"),
            description: text("description"),
        })
        .filter(|b| !b.id.is_empty() && !b.title.is_empty())
}

/// The day of the daily note a block stands in.
pub fn day(block: &TimeBlock, zone: Tz) -> NaiveDate {
    block.start.with_timezone(&zone).date_naive()
}

/// The entry of `block`; `None` when it does not lie inside its own day (it may end at the next midnight).
pub fn encode(block: &TimeBlock, zone: Tz) -> Option<Value> {
    let start = block.start.with_timezone(&zone).naive_local();
    let end = block.end.with_timezone(&zone).naive_local();
    let day = start.date();
    let end_text = if end.date() == day {
        end.format("%H:%M").to_string()
    } else if end == day.succ_opt()?.and_time(NaiveTime::MIN) {
        if start.time() == NaiveTime::MIN { "24:00" } else { "00:00" }.to_owned()
    } else {
        return None;
    };
    if end <= start || block.title.trim().is_empty() || block.id.is_empty() {
        return None;
    }
    let mut o = Map::new();
    o.insert("id".into(), block.id.clone().into());
    o.insert("title".into(), block.title.clone().into());
    o.insert("startTime".into(), start.format("%H:%M").to_string().into());
    o.insert("endTime".into(), end_text.into());
    if !block.tasks.is_empty() {
        o.insert("attachments".into(), block.tasks.clone().into());
    }
    if let Some(color) = &block.color {
        o.insert("color".into(), color.clone().into());
    }
    if let Some(description) = &block.description {
        o.insert("description".into(), description.clone().into());
    }
    Some(Value::Object(o))
}

/// A new id in the form of TaskNotes: `tb-<milliseconds>-<nine letters or digits>`.
pub fn new_id(now: DateTime<Utc>) -> String {
    let random = uuid::Uuid::new_v4().simple().to_string();
    format!("tb-{}-{}", now.timestamp_millis(), random.get(..9).unwrap_or("0"))
}

/// The raw entries of the property; `None` when the front matter cannot be read or the property is no list.
fn items(yaml: &str) -> Option<Vec<Value>> {
    notes::set_property(yaml, "olivinProbe", None)?;
    match notes::property(yaml, KEY) {
        None | Some(Value::Null) => Some(vec![]),
        Some(Value::Array(items)) => Some(items),
        Some(_) => None,
    }
}

fn found(items: &[Value], day: NaiveDate, previous: &TimeBlock, zone: Tz) -> Option<usize> {
    items.iter().position(|item| item.as_object().and_then(|o| decode(o, day, zone)).as_ref() == Some(previous))
}

/// The entry of `previous` as it stands in the note, with every key Olivine does not know.
pub fn raw(yaml: &str, day: NaiveDate, previous: &TimeBlock, zone: Tz) -> Option<Map<String, Value>> {
    let items = items(yaml)?;
    let item = items.get(found(&items, day, previous, zone)?)?;
    item.as_object().cloned()
}

/// The front matter `yaml` of the note of `day` with one change: `previous` replaced by `block`, taken out (`block` is
/// `None`), or `block` added. Every other entry and line keeps its bytes, unknown keys of the changed entry stay; `base`
/// is the entry a block brings along from another note. `None` when `previous` is not there as it was, the block does
/// not fit its day, or the front matter cannot be read.
pub fn change(
    yaml: &str,
    day: NaiveDate,
    previous: Option<&TimeBlock>,
    block: Option<&TimeBlock>,
    base: Option<&Map<String, Value>>,
    zone: Tz,
) -> Option<String> {
    let old = items(yaml)?;
    let at = match previous {
        Some(p) => Some(found(&old, day, p, zone)?),
        None => None,
    };
    let entry = match block {
        Some(block) => {
            let mut map = base.or_else(|| old.get(at?)?.as_object()).cloned().unwrap_or_default();
            let Value::Object(known) = encode(block, zone)? else { return None };
            for key in ["attachments", "color", "description"] {
                let had_value = map.get(key).is_some_and(|v| {
                    v.as_str().is_some_and(|s| !s.is_empty()) || v.as_array().is_some_and(|a| !a.is_empty())
                });
                if !known.contains_key(key) && had_value {
                    map.shift_remove(key);
                }
            }
            map.extend(known);
            Some(Value::Object(map))
        }
        None => None,
    };
    let mut new = old.clone();
    match (at, &entry) {
        (Some(i), Some(e)) => *new.get_mut(i)? = e.clone(),
        (Some(i), None) => {
            new.remove(i);
        }
        (None, Some(e)) => new.push(e.clone()),
        (None, None) => return Some(yaml.into()),
    }
    let wanted = (!new.is_empty()).then_some(Value::Array(new));
    splice(yaml, at, entry.as_ref(), old.len())
        .filter(|out| notes::property(out, KEY) == wanted)
        .or_else(|| notes::set_property(yaml, KEY, wanted))
}

/// Writes only the lines of the entry `at` (`None`: a new one behind the last). `None` when the list is not written
/// line by line, one entry under another.
fn splice(yaml: &str, at: Option<usize>, entry: Option<&Value>, count: usize) -> Option<String> {
    let mut offset = 0;
    let mut inside = false;
    let mut indent = None;
    let mut ranges: Vec<std::ops::Range<usize>> = vec![];
    for line in yaml.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let text = line.trim();
        if !inside {
            inside = line
                .strip_prefix(KEY)
                .and_then(|r| r.strip_prefix(':'))
                .is_some_and(|r| r.trim().is_empty() || r.trim_start().starts_with('#'));
            continue;
        }
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        let depth = line.len() - line.trim_start().len();
        if (text == "-" || text.starts_with("- ")) && indent.is_none_or(|i| i == depth) {
            indent = Some(depth);
            ranges.push(start..offset);
        } else if indent.is_some_and(|i| depth > i) {
            ranges.last_mut()?.end = offset;
        } else {
            break;
        }
    }
    if ranges.len() != count || count == 0 || count == 1 && entry.is_none() {
        return None;
    }
    let indent = indent?;
    let line_end = if yaml.contains("\r\n") { "\r\n" } else { "\n" };
    let mut written = String::new();
    if let Some(entry) = entry {
        let whole = notes::set_property("", KEY, Some(Value::Array(vec![entry.clone()])))?;
        let lines: Vec<&str> = whole.lines().skip(1).collect();
        let own = lines.first().map(|l| l.len() - l.trim_start().len())?;
        for line in lines {
            written.push_str(&" ".repeat(indent));
            written.push_str(line.get(own..)?);
            written.push_str(line_end);
        }
    }
    let range = match at {
        Some(i) => ranges.get(i)?.clone(),
        None => {
            let end = ranges.last()?.end;
            if !yaml.get(..end)?.ends_with('\n') {
                written.insert_str(0, line_end);
            }
            end..end
        }
    };
    let mut out = yaml.to_owned();
    out.replace_range(range, &written);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }
    fn block(id: &str, start: &str, end: &str) -> TimeBlock {
        TimeBlock { id: id.into(), title: "Deep work".into(), start: at(start), end: at(end), ..Default::default() }
    }
    const DAY: &str = "2025-03-04";

    fn date(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }
    fn add(yaml: &str, b: &TimeBlock, zone: Tz) -> Option<String> {
        change(yaml, day(b, zone), None, Some(b), None, zone)
    }

    #[test]
    fn a_block_is_written_in_the_form_of_tasknotes_and_read_back() {
        let mut b = block("tb-1", "2025-03-04T09:00:00Z", "2025-03-04T10:30:00Z");
        b.tasks = vec!["[[Task A]]".into()];
        b.description = Some("focus".into());
        let yaml = add("", &b, chrono_tz::UTC).unwrap();
        for key in [
            "timeblocks:",
            "id: tb-1",
            "title: Deep work",
            "startTime:",
            "09:00",
            "endTime:",
            "10:30",
            "attachments:",
            "[[Task A]]",
            "description: focus",
        ] {
            assert!(yaml.contains(key), "{key} in {yaml}");
        }
        assert_eq!(read(&yaml, date(DAY), chrono_tz::UTC), vec![b]);
    }

    #[test]
    fn other_properties_keep_their_bytes_and_the_property_goes_with_the_last_block() {
        let yaml = "title:   Day # comment\ntags: [a, b]\nn: 01234\n";
        let b = block("tb-1", "2025-03-04T09:00:00Z", "2025-03-04T10:00:00Z");
        let written = add(yaml, &b, chrono_tz::UTC).unwrap();
        assert!(written.starts_with(yaml), "{written}");
        assert_eq!(change(&written, date(DAY), Some(&b), None, None, chrono_tz::UTC).unwrap(), yaml);
    }

    #[test]
    fn a_block_may_end_at_the_next_midnight_but_not_later() {
        let zone: Tz = "Europe/Berlin".parse().unwrap();
        let b = block("tb-1", "2025-03-04T22:00:00Z", "2025-03-04T23:00:00Z");
        let value = encode(&b, zone).unwrap();
        assert_eq!(value["startTime"], "23:00");
        assert_eq!(value["endTime"], "00:00");
        let yaml = add("", &b, zone).unwrap();
        assert_eq!(read(&yaml, date(DAY), zone), vec![b]);
        assert!(encode(&block("tb-2", "2025-03-04T22:00:00Z", "2025-03-05T01:00:00Z"), zone).is_none());
        assert!(
            encode(
                &TimeBlock { title: " ".into(), ..block("x", "2025-03-04T09:00:00Z", "2025-03-04T10:00:00Z") },
                zone
            )
            .is_none()
        );
    }

    /// Two entries Olivine cannot take and one with a key it does not know.
    const HAND: &str = "a: 1\ntimeblocks:\n  # mine\n  - id: b\n    title:  Backwards\n    startTime: \"11:00\"\n    endTime: \"10:00\"\n  - id: a\n    title: Ok\n    startTime: \"09:00\"\n    endTime: \"10:00\"\n    mood:   good\n  - {title: No id, startTime: \"09:00\", endTime: \"10:00\"}\nz: 2\n";

    #[test]
    fn entries_olivine_does_not_take_and_unknown_keys_survive_every_change() {
        let zone = chrono_tz::UTC;
        let blocks = read(HAND, date(DAY), zone);
        assert_eq!(blocks.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), ["a"]);
        let a = blocks[0].clone();
        let others = [
            "  # mine\n  - id: b\n    title:  Backwards\n",
            "  - {title: No id, startTime: \"09:00\", endTime: \"10:00\"}\nz: 2\n",
            "a: 1\n",
        ];
        let renamed = TimeBlock { title: "New".into(), ..a.clone() };
        let changed = change(HAND, date(DAY), Some(&a), Some(&renamed), None, zone).unwrap();
        let added = add(HAND, &block("c", "2025-03-04T13:00:00Z", "2025-03-04T14:00:00Z"), zone).unwrap();
        let removed = change(HAND, date(DAY), Some(&a), None, None, zone).unwrap();
        for out in [&changed, &added, &removed] {
            for part in others {
                assert!(out.contains(part), "{part:?} in {out}");
            }
        }
        assert!(changed.contains("mood: good") && changed.contains("title: New"), "{changed}");
        assert!(added.contains("    mood:   good\n"), "{added}");
        assert!(!removed.contains("mood"), "{removed}");
        assert_eq!(raw(HAND, date(DAY), &a, zone).unwrap()["mood"], "good");
        assert!(change(&changed, date(DAY), Some(&a), None, None, zone).is_none(), "stale");
        assert!(change("timeblocks: text\n", date(DAY), None, Some(&a), None, zone).is_none());
    }

    #[test]
    fn a_new_entry_follows_the_line_ends_of_the_note() {
        let a = block("a", "2025-03-04T09:00:00Z", "2025-03-04T10:00:00Z");
        let yaml = add("", &a, chrono_tz::UTC).unwrap().replace('\n', "\r\n");
        let out = add(&yaml, &block("c", "2025-03-04T13:00:00Z", "2025-03-04T14:00:00Z"), chrono_tz::UTC).unwrap();
        assert!(out.starts_with(&yaml) && !out.replace("\r\n", "").contains('\n'), "{out:?}");
        assert!(new_id(at("2025-03-04T09:00:00Z")).starts_with("tb-1741078800000-"));
    }
}
