//! CalDAV task projection and three-way reconciliation. No I/O.
use crate::{
    TaskNote,
    ics::{self, escape, line, unescape},
    rrule::datetime,
};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use olivin_core::VaultPath;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Canonical wire fields, also used to detect local edits. No body or private metadata.
pub fn fields(task: &TaskNote) -> Result<String, &'static str> {
    let mut out = String::new();
    line(&mut out, &format!("SUMMARY:{}", escape(&task.title)));
    let status = match task.status.to_ascii_lowercase().as_str() {
        "done" | "completed" => "COMPLETED",
        "in-progress" | "in-process" => "IN-PROCESS",
        "cancelled" | "canceled" => "CANCELLED",
        _ => "NEEDS-ACTION",
    };
    line(&mut out, &format!("STATUS:{status}"));
    let priority = match task.priority.as_str() {
        "highest" | "high" => 1,
        "low" | "lowest" => 9,
        "normal" => 5,
        _ => 0,
    };
    line(&mut out, &format!("PRIORITY:{priority}"));
    for (name, raw) in [("DUE", &task.due), ("DTSTART", &task.scheduled), ("COMPLETED", &task.completed_date)] {
        let Some(value) = raw else { continue };
        let date = datetime(value).ok_or("Invalid task date")?;
        let format = if name == "COMPLETED" {
            ":%Y%m%dT%H%M%SZ"
        } else if value.contains('T') {
            ":%Y%m%dT%H%M%S"
        } else {
            ";VALUE=DATE:%Y%m%d"
        };
        line(&mut out, &format!("{name}{}", date.format(format)));
    }
    if !task.tags.is_empty() {
        let tags = task.tags.iter().map(|t| escape(t)).collect::<Vec<_>>().join(",");
        line(&mut out, &format!("CATEGORIES:{tags}"));
    }
    if let Some(rule) = &task.recurrence {
        let rule = rule.split("FREQ=").nth(1).and_then(|s| s.lines().next()).ok_or("Invalid task recurrence")?;
        if rule.contains(['\r', ':']) {
            return Err("Invalid task recurrence");
        }
        line(&mut out, &format!("RRULE:FREQ={rule}"));
    }
    Ok(out)
}

/// Keep UID, alarms and other server-only properties on replacement.
pub fn calendar(uid: &str, previous: Option<&str>, fields: &str, now: DateTime<Utc>) -> String {
    let mut out = String::new();
    let new = format!(
        "BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:-//Olivine//Tasks//EN\nBEGIN:VTODO\nUID:{}\nEND:VTODO\nEND:VCALENDAR",
        escape(uid)
    );
    let mut task = false;
    for raw in ics::unfold(previous.unwrap_or(&new)) {
        match raw.as_str() {
            "BEGIN:VTODO" => {
                task = true;
                line(&mut out, &raw);
                line(&mut out, &now.format("DTSTAMP:%Y%m%dT%H%M%SZ").to_string());
                out.push_str(fields);
                continue;
            }
            "END:VTODO" | "BEGIN:VALARM" => task = false,
            "END:VALARM" => task = true,
            _ => (),
        }
        let key = raw.split([';', ':']).next().unwrap_or_default().to_ascii_uppercase();
        if task
            && matches!(
                key.as_str(),
                "DTSTAMP"
                    | "SUMMARY"
                    | "STATUS"
                    | "PRIORITY"
                    | "DUE"
                    | "DTSTART"
                    | "COMPLETED"
                    | "CATEGORIES"
                    | "RRULE"
            )
        {
            continue;
        }
        line(&mut out, &raw);
    }
    out
}

fn categories(raw: &str) -> Vec<String> {
    let mut tags = vec![];
    let mut escaped = false;
    for tag in raw
        .split(|c| {
            let separator = c == ',' && !escaped;
            escaped = c == '\\' && !escaped;
            separator
        })
        .filter(|s| !s.is_empty())
    {
        tags.push(unescape(tag));
    }
    tags
}

pub fn read(data: &str, mut task: TaskNote, zone: Tz) -> Result<TaskNote, &'static str> {
    let (_, items) = ics::components(data, "VTODO");
    let [item] = items.as_slice() else { return Err("Expected one VTODO per resource") };
    if item.get("UID").is_none_or(str::is_empty) {
        return Err("Missing VTODO UID");
    }
    task.title = unescape(item.get("SUMMARY").unwrap_or("Task"));
    task.status = match item.get("STATUS").unwrap_or_default().to_ascii_uppercase().as_str() {
        "COMPLETED" => "done",
        "IN-PROCESS" => "in-progress",
        "CANCELLED" => "cancelled",
        _ => "open",
    }
    .into();
    task.priority = match item.get("PRIORITY").and_then(|s| s.parse::<u8>().ok()) {
        Some(1..=4) => "high",
        Some(5) => "normal",
        Some(6..=9) => "low",
        _ => "none",
    }
    .into();
    let date = |key| {
        item.fields(key)
            .next()
            .map(|(k, v)| {
                let value = if key == "COMPLETED" { Some(v.to_owned()) } else { ics::local_date(k, v, zone) };
                let dt = value.as_deref().and_then(datetime).ok_or("Invalid VTODO date")?;
                Ok::<_, &'static str>(
                    dt.format(if v.contains('T') && key != "COMPLETED" { "%FT%H:%M" } else { "%F" }).to_string(),
                )
            })
            .transpose()
    };
    task.due = date("DUE")?;
    task.scheduled = date("DTSTART")?;
    task.completed_date = date("COMPLETED")?;
    task.tags = item.fields("CATEGORIES").flat_map(|(_, s)| categories(s)).collect();
    task.recurrence = item.get("RRULE").map(str::to_owned);
    Ok(task)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Link {
    pub href: String,
    pub etag: String,
    pub hash: String,
}
pub type State = BTreeMap<VaultPath, Link>;

#[derive(Debug, PartialEq)]
pub enum Action {
    Push(VaultPath),
    Pull { href: String, path: Option<VaultPath>, conflict: bool },
    Archive(VaultPath),
    Delete(VaultPath),
    Forget(VaultPath),
}

/// The caller omits unsynced archived notes and verifies missing paths really were deleted.
pub fn plan(local: &BTreeMap<VaultPath, String>, remote: &BTreeMap<String, Item>, state: &State) -> Vec<Action> {
    let mut actions = Vec::new();
    let mut new: std::collections::BTreeSet<_> = remote.keys().collect();
    for (path, link) in state {
        new.remove(&link.href);
        let action = match (local.get(path), remote.get(&link.href)) {
            (None, None) => Action::Forget(path.clone()),
            (None, Some(_)) => Action::Delete(path.clone()),
            (Some(_), None) => Action::Archive(path.clone()),
            (Some(hash), Some(item)) if link.etag != item.etag => {
                Action::Pull { href: link.href.clone(), path: Some(path.clone()), conflict: *hash != link.hash }
            }
            (Some(hash), Some(_)) if *hash != link.hash => Action::Push(path.clone()),
            _ => continue,
        };
        actions.push(action);
    }
    actions.extend(local.keys().filter(|p| !state.contains_key(p)).cloned().map(Action::Push));
    actions.extend(new.into_iter().map(|href| Action::Pull { href: href.clone(), path: None, conflict: false }));
    actions
}

pub const QUERY: &str = r#"<C:calendar-query xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
<D:prop><D:getetag/><C:calendar-data/></D:prop>
<C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="VTODO"/></C:comp-filter></C:filter>
</C:calendar-query>"#;

pub struct Item {
    pub etag: String,
    pub data: String,
}

/// An incomplete listing must never look like remote deletions.
pub fn report(xml: &str) -> Result<BTreeMap<String, Item>, &'static str> {
    const DAV: &str = "DAV:";
    const INVALID: &str = "Invalid CalDAV multistatus";
    let doc = roxmltree::Document::parse(xml).map_err(|_| INVALID)?;
    let root = doc.root_element();
    if !root.has_tag_name((DAV, "multistatus")) {
        return Err(INVALID);
    }
    let mut items = BTreeMap::new();
    for response in root.children().filter(|n| n.is_element()) {
        if !response.has_tag_name((DAV, "response")) {
            return Err(INVALID);
        }
        let text = |ns: &str, name: &str| {
            response
                .descendants()
                .find(|n| n.has_tag_name((ns, name)))
                .and_then(|n| n.text())
                .filter(|s| !s.trim().is_empty())
                .ok_or(INVALID)
        };
        for status in response.descendants().filter(|n| n.has_tag_name((DAV, "status"))) {
            if status.text().and_then(|s| s.split_whitespace().nth(1)) != Some("200") {
                return Err("Unsuccessful CalDAV property status");
            }
        }
        let href = text(DAV, "href")?.trim().to_owned();
        let etag = text(DAV, "getetag")?.trim().to_owned();
        let data = text("urn:ietf:params:xml:ns:caldav", "calendar-data")?.to_owned();
        if items.insert(href, Item { etag, data }).is_some() {
            return Err(INVALID);
        }
    }
    Ok(items)
}

#[cfg(test)]
mod mapping_tests {
    use super::*;

    #[test]
    fn every_three_way_decision() {
        let path = VaultPath::new("note.md").unwrap();
        let href = "one.ics".to_owned();
        let link = Link { href: href.clone(), etag: "a".into(), hash: "1".into() };
        let mut state = State::new();
        let mut remote = BTreeMap::from([(href.clone(), Item { etag: "a".into(), data: String::new() })]);
        let mut local = BTreeMap::from([(path.clone(), "1".to_owned())]);
        let pull = |path, conflict| Action::Pull { href: href.clone(), path, conflict };
        assert_eq!(plan(&local, &remote, &state), [Action::Push(path.clone()), pull(None, false)]);
        state.insert(path.clone(), link);
        assert!(plan(&local, &remote, &state).is_empty());
        local.insert(path.clone(), "2".into());
        assert_eq!(plan(&local, &remote, &state), [Action::Push(path.clone())]);
        remote.get_mut(&href).unwrap().etag = "b".into();
        assert_eq!(plan(&local, &remote, &state), [pull(Some(path.clone()), true)]);
        local.insert(path.clone(), "1".into());
        assert_eq!(plan(&local, &remote, &state), [pull(Some(path.clone()), false)]);
        assert_eq!(plan(&local, &BTreeMap::new(), &state), [Action::Archive(path.clone())]);
        local.clear();
        assert_eq!(plan(&local, &remote, &state), [Action::Delete(path.clone())]);
        remote.clear();
        assert_eq!(plan(&local, &remote, &state), [Action::Forget(path)]);
    }

    #[test]
    fn listing_requires_complete_etags_and_data() {
        let xml = r#"<multistatus xmlns="DAV:"><response><href>/x.ics</href><propstat><prop><getetag>&quot;x&quot;</getetag><calendar-data xmlns="urn:ietf:params:xml:ns:caldav">a&amp;b</calendar-data></prop><status>HTTP/1.1 200 OK</status></propstat></response></multistatus>"#;
        let items = report(xml).unwrap();
        let item = items.get("/x.ics").unwrap();
        assert_eq!(item.etag, "\"x\"");
        assert_eq!(item.data, "a&b");
        let (_, body) = xml.split_once('>').unwrap();
        let duplicate = xml.replace("</multistatus>", body);
        for bad in [
            duplicate,
            xml.replace("response", "other"),
            xml.replace("200", "404"),
            xml.replace("getetag", "other"),
            "<html/>".to_owned(),
        ] {
            assert!(report(&bad).is_err());
        }
    }

    #[test]
    fn malformed_identity_and_rule_are_rejected() {
        let task = TaskNote { recurrence: Some("FREQ=DAILY:bad".into()), ..Default::default() };
        assert_eq!(fields(&task), Err("Invalid task recurrence"));
        assert_eq!(read("BEGIN:VTODO\nUID:\nEND:VTODO", task, chrono_tz::UTC), Err("Missing VTODO UID"));
    }

    #[test]
    fn round_trip_folded_task_without_private_fields() {
        let task = TaskNote {
            title: "a,b;\\\nä".repeat(30),
            status: "done".into(),
            priority: "high".into(),
            due: Some("2026-03-04".into()),
            scheduled: Some("2026-03-03T12:15".into()),
            tags: vec!["a,b".into(), "x\\".into(), "y".into()],
            completed_date: Some("2026-03-03".into()),
            recurrence: Some("FREQ=WEEKLY;BYDAY=MO".into()),
            projects: vec!["private".into()],
            ..Default::default()
        };
        let data = calendar("todo", None, &fields(&task).unwrap(), Utc::now());
        assert!(!data.contains("private"));
        assert!(data.lines().all(|l| l.len() <= 75));
        assert!(data.contains("COMPLETED:20260303T000000Z"));
        assert_eq!(
            read(&data, TaskNote { projects: task.projects.clone(), ..Default::default() }, chrono_tz::UTC).unwrap(),
            task
        );
    }

    #[test]
    fn server_zone_status_priority_and_unmapped_fields() {
        let raw = "BEGIN:VCALENDAR\nBEGIN:VTODO\nUID:original\nDTSTART:20260701T230000Z\nDESCRIPTION:keep\nBEGIN:VALARM\nSUMMARY:alarm\nEND:VALARM\nEND:VTODO\nEND:VCALENDAR";
        let mut task = read(raw, TaskNote::default(), chrono_tz::Europe::Berlin).unwrap();
        assert_eq!(task.scheduled.as_deref(), Some("2026-07-02T01:00"));
        for (status, wire, priority, number) in [
            ("open", "NEEDS-ACTION", "highest", 1),
            ("in-progress", "IN-PROCESS", "normal", 5),
            ("cancelled", "CANCELLED", "lowest", 9),
            ("done", "COMPLETED", "low", 9),
        ] {
            task.status = status.into();
            task.priority = priority.into();
            let data = calendar("unused", Some(raw), &fields(&task).unwrap(), Utc::now());
            for s in [
                "UID:original",
                "SUMMARY:alarm",
                "DESCRIPTION:keep",
                &format!("STATUS:{wire}"),
                &format!("PRIORITY:{number}"),
            ] {
                assert!(data.contains(s));
            }
            assert_eq!(read(&data, TaskNote::default(), chrono_tz::UTC).unwrap().status, status);
        }
    }
}
