#![cfg(test)]

use chrono::{DateTime, NaiveDate, Utc};
use olivin_core::VaultPath;
use olivin_tasks::{TaskNote, capture::*, model::Dependency, notes::*, rrule::*, time::*};
use serde_json::json;
fn day() -> NaiveDate {
    "2026-01-05".parse().unwrap()
}
fn now() -> DateTime<Utc> {
    "2026-01-05T12:00:00Z".parse().unwrap()
}
fn path(s: &str) -> VaultPath {
    VaultPath::new(s).unwrap()
}

#[test]
fn n01_n02_identification_and_hidden_tags() {
    let yaml = "tags: [task, task/a, old]\nkind: null\nis-task: true";
    assert!(Identifier::default().matches(yaml).unwrap());
    for (key, value) in [("kind", ""), ("is-task", "true")] {
        assert!(Identifier::Property { key: key.into(), value: value.into() }.matches(yaml).unwrap())
    }
    assert!(Identifier::Property { key: String::new(), value: String::new() }.matches(yaml).is_err());
    let mut t = read(yaml, &FieldMap::default());
    Identifier::default().edit_tags(&mut t, vec!["new".into()], true);
    assert_eq!(t.tags, ["task", "task/a", "new"]);
}
#[test]
fn n04_n10_mapped_yaml_keeps_order_and_typed_values() {
    let map = FieldMap([("status".into(), "Is it?".into()), ("id".into(), "task-id".into())].into());
    let yaml = "first: [a, b]\nIs it?: false\ntask-id: ab\nlast: {x: 2}\ntimeEntries: [{startTime: '2026-01-01T10:00:00Z'}]\nreminders: [{type: relative, id: abc, relatedTo: due, offset: -PT5M}]\nblockedBy: [{uid: other}]\n";
    let mut t = read(yaml, &map);
    assert_eq!(t.status, "false");
    assert_eq!(t.extra.get("id"), Some(&json!("ab")));
    assert_eq!(t.blocked_by.len(), 1);
    assert_eq!(t.reminders.len(), 1);
    assert_eq!(t.time_entries.len(), 1);
    t.status = "true".into();
    t.due = Some("2026-01-20T14:00".into());
    t.time_entries.clear();
    let updated = write(&t, &map, yaml);
    assert!(updated.find("first") < updated.find("last"));
    assert!(updated.contains("true"));
    assert_eq!(read(&updated, &map), t);
    assert_eq!(write(&t, &map, "invalid: ["), "invalid: [");
    assert_eq!(read(&write(&t, &map, ""), &map), t);
}
#[test]
fn n05_n13_n14_template_paths_keep_original_titles() {
    let current = path("Work/Source.md");
    let task = TaskNote {
        title: "My: task".into(),
        projects: vec!["[[Work/Goal]]".into()],
        tags: vec!["todo".into()],
        ..Default::default()
    };
    let tpl = Template {
        task: &task,
        current: Some(&current),
        now: now().fixed_offset(),
        filename: "new",
        details: "details",
        uuid: uuid::Uuid::nil(),
        variables: Default::default(),
    };
    assert_eq!(tpl.render("{{titleCamel}} {{currentNoteTitle}} {{parentNote}} {{week}} {{quarter}} {{hashtags}} {{details}} {{missing}}",false),"myTask Source Work/Source 02 1 #todo details ");
    let dest =
        tpl.destination("{{projectFolder}}/./Tasks", "{{title}}", &[path("Work/Tasks/My task.md")].into()).unwrap();
    assert_eq!(dest, path("Work/Tasks/My task 1.md"));
    assert!(tpl.destination("../escape", "x", &Default::default()).is_none());
    assert!(write_named(&task, &dest, &FieldMap::default(), "").contains("My: task"));
}
#[test]
fn n06_n07_cycle_and_priority_order() {
    let mut all = statuses();
    all.iter_mut().find(|s| s.value == "open").unwrap().skip = true;
    assert_eq!(next_status(&all, "none").unwrap().value, "in-progress");
    assert_eq!(priorities().last().unwrap().value, "high");
}
#[test]
fn n08_n09_defaults_do_not_replace_explicit_projects() {
    let d = Defaults {
        fields: TaskNote { projects: vec!["A".into()], time_estimate: Some(0), ..Default::default() },
        scheduled: DefaultDay::Tomorrow,
        due: DefaultDay::NextWeek,
        projects_only_if_empty: true,
    };
    let mut t = TaskNote { projects: vec!["B".into()], ..Default::default() };
    d.apply(&mut t, day());
    assert_eq!(t.projects, ["B"]);
    assert_eq!(t.time_estimate, None);
    assert_eq!(t.due.as_deref(), Some("2026-01-12"));
    assert_eq!(t.scheduled.as_deref(), Some("2026-01-06"));
}
#[test]
fn n11_filter_combines_constraints() {
    let f = FileFilter {
        folders: vec![path("Work")],
        property: Some("kind".into()),
        values: vec!["Done".into()],
        negative: true,
        ..Default::default()
    };
    let p = read("kind: [active]", &FieldMap::default()).extra;
    assert!(f.matches(&path("Work/a.md"), &[], &p));
    assert!(!f.matches(&path("Workshop/a.md"), &[], &p));
    assert!(!f.matches(&path("Work/a.md"), &[], &read("kind: [done]", &FieldMap::default()).extra));
}
#[test]
fn n11_n12_n15_n27_n28_preferences_and_capture_fields() {
    let mut p = Preferences { double_click: Click::Ignore, iso_dates: true, twelve_hour: true, ..Default::default() };
    p.create.required.insert("effort".into());
    p.create.sync_custom(&["effort".into()]);
    p.create.sync_custom(&["effort".into()]);
    assert_eq!(p.create.groups.len(), 1);
    assert!(p.edit.groups.is_empty());
    assert_eq!(p.double_click, Click::Ignore);
    assert_eq!(p.create.missing(&TaskNote::default()), ["effort"]);
    let mut settings = CaptureSettings::default();
    settings.triggers.insert("effort".into(), "%".into());
    settings.field_types.insert("effort".into(), FieldKind::Number);
    let task = parse("Do [this #link](https://a) %3 January 15th 1h30m", &settings, day()).task;
    assert_eq!(task.title, "Do [this #link](https://a)");
    assert_eq!(task.time_estimate, Some(90));
    assert_eq!(task.due.as_deref(), Some("2026-01-15"));
    assert_eq!(task.extra.get("effort"), Some(&json!(3)));
    assert!(p.create.missing(&task).is_empty());
    assert_eq!(p.display("2026-01-05T13:00", false).as_deref(), Some("2026-01-05 1:00 PM"));
    assert!(p.show_release("1", false));
    p.last_seen_release = Some("1".into());
    assert!(!p.show_release("1", false));
    assert!(p.show_release("1", true));
}
#[test]
fn n16_n17_selectors_dates_and_repeat() {
    let c = parse(
        "Call +[[Big Team]] #one @home *open !high due tomorrow at 3pm 2h every Monday\n#literal",
        &Default::default(),
        day(),
    );
    assert_eq!(c.task.title, "Call");
    assert_eq!(c.details, "#literal");
    assert_eq!(c.task.projects, ["[[Big Team]]"]);
    assert_eq!(c.task.status, "open");
    assert_eq!(c.task.priority, "high");
    assert_eq!(c.task.due.as_deref(), Some("2026-01-06T15:00"));
    assert_eq!(c.task.time_estimate, Some(120));
    assert_eq!(c.task.recurrence.as_deref(), Some("FREQ=WEEKLY;BYDAY=MO"));
    let c = parse("Anrufen geplant morgen um 13:15 Uhr jeden Freitag 30 Minuten", &Default::default(), day());
    assert_eq!(c.task.title, "Anrufen");
    assert_eq!(c.task.scheduled.as_deref(), Some("2026-01-06T13:15"));
    assert_eq!(c.task.time_estimate, Some(30));
}
#[test]
fn n18_n19_literals_backspace_and_suggestions() {
    let mut s = CaptureSettings::default();
    s.manual.insert("priority".into());
    s.released.push(0..2);
    let c = parse("#a @home+X a@b.com [[A #b]] `tomorrow` \\today !high", &s, day());
    assert_eq!(c.task.title, "#a +X a@b.com [[A #b]] tomorrow today");
    assert!(c.task.priority.is_empty());
    assert_eq!(c.task.contexts, ["home"]);
    assert_eq!(
        suggest(&vec![Suggestion { tokens: vec!["Alias".into()], ..Default::default() }; 23], "alias").len(),
        20
    );
}
#[test]
fn n03_n20_zone_precedence_and_dst_wall_clock() {
    assert_eq!(zone(Some("Europe/Berlin"), Some("UTC"), chrono_tz::Asia::Tokyo), chrono_tz::Europe::Berlin);
    assert_eq!(shift("2026-03-28T09:00", 1, false).as_deref(), Some("2026-03-29T09:00"));
}
#[test]
fn n21_n22_n23_links_dependencies_and_attachments() {
    let mut t = TaskNote::default();
    let p = path("A B.md");
    assert_eq!(link(&p, true), "[A B](A%20B.md)");
    assert_eq!(link(&p, false), "[[A B]]");
    let d = Dependency { uid: "other".into(), ..Default::default() };
    assert!(!block(&mut t, "other", d.clone()));
    assert!(block(&mut t, "me", d.clone()));
    assert!(!block(&mut t, "me", d));
    assert!(!attach(&mut t, &path("bad#.png"), &["png"]));
    assert!(attach(&mut t, &path("good.png"), &["png"]));
}
#[test]
fn n24_n25_n26_complete_archive_repeat() {
    let mut t = TaskNote::default();
    assert!(complete(&mut t, day(), &statuses()));
    let mut plan = archive(&path("A.md"), &t, "- [x] ok", true, Some(&path("Archive")), None).unwrap();
    assert_eq!(plan.after, path("Archive/A.md"));
    assert_eq!(repeat(&mut plan.task, &plan.body, &statuses(), "open", true).as_deref(), Some("- [ ] ok"));
    assert_eq!(plan.task.complete_instances, ["2026-01-05"]);
    assert!(!plan.task.archived);
}
#[test]
fn i02_i03_i04_conversion_preserves_existing_data() {
    let s = CaptureSettings::default();
    let c = convert("  > - [ ] Call [[A|note]] 📅 2026-02-01\nNotes", &s, day(), false).unwrap();
    assert_eq!(c.prefix, "  > - ");
    assert_eq!(c.target.as_deref(), Some("A"));
    assert_eq!(c.task.title, "Call");
    assert_eq!(c.task.due.as_deref(), Some("2026-02-01"));
    let (yaml, body) =
        convert_existing("title: Existing", "Before", &FieldMap::default(), &TaskNote::default(), Some(&c)).unwrap();
    assert!(yaml.contains("Existing"));
    assert!(body.starts_with("Before\nCall"));
    assert!(body.ends_with("Notes"));
    assert_eq!(bulk("- [ ] A\nplain\n- [x] B", &s, day(), true).len(), 2);
    assert_eq!(inline("here", "[[A]]"), "here\n[[A]]");
}

fn series() -> TaskNote {
    TaskNote {
        scheduled: Some("2026-01-05T09:00".into()),
        due: Some("2026-01-07".into()),
        recurrence: Some("DTSTART:20260105T090000Z;FREQ=DAILY;COUNT=3".into()),
        status: "open".into(),
        ..Default::default()
    }
}
#[test]
fn r01_rule_range_exclusions_and_last_weekday() {
    let rule=Rule::parse("DTSTART:20260101\nRRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;UNTIL=20260331\nEXDATE:20260227\nRDATE:20260228",None).unwrap();
    let dates = rule.occurrences(day(), "2026-05-01".parse().unwrap(), 10);
    assert_eq!(
        dates.iter().map(|d| d.date().to_string()).collect::<Vec<_>>(),
        ["2026-01-30", "2026-02-28", "2026-03-31"]
    );
    assert!(Rule::parse("FREQ=YEARLY;BYMONTH=1;BYMONTHDAY=5;INTERVAL=2", Some("2026-01-05")).unwrap().contains(day()));
}
#[test]
fn r02_r08_skip_reset_and_end() {
    let mut t = series();
    record(&mut t, day(), Action::Skip, &statuses(), true, true).unwrap();
    assert_eq!(t.scheduled.as_deref(), Some("2026-01-06T09:00"));
    assert_eq!(t.due.as_deref(), Some("2026-01-08"));
    assert_eq!(t.status, "none");
    for date in ["2026-01-06", "2026-01-07"] {
        record(&mut t, date.parse().unwrap(), Action::Complete, &statuses(), false, true).unwrap()
    }
    assert_eq!(t.status, "done");
    assert_eq!(t.skipped_instances, ["2026-01-05"]);
}
#[test]
fn r03_r04_r05_materialized_identity_and_history() {
    let mut t = series();
    t.extra.insert("occurrence_materialization".into(), json!("on_completion"));
    assert!(generate_next(&t, Action::Complete));
    assert_eq!(variables(day()).get("occurrenceWeek").unwrap(), "2026-W02");
    reschedule(&mut t, "2026-01-07T10:00", false).unwrap();
    let child = materialize(&t, "[[A]]", day(), "2026-01-07T10:00");
    assert!(child.recurrence.is_none());
    assert!(child_for(&[child], "[[A]]", day()).is_some());
    record(&mut t, "2026-01-07".parse().unwrap(), Action::Complete, &statuses(), false, false).unwrap();
    assert_eq!(t.complete_instances, ["2026-01-05"]);
    reconcile(&mut t, day(), Action::Clear);
    assert!(t.complete_instances.is_empty());
}
#[test]
fn r06_r07_reanchor_and_pattern_moves() {
    let mut t = series();
    t.recurrence_anchor = Some("completion".into());
    t.skipped_instances = vec!["2026-01-04".into(), "2026-01-08".into()];
    reschedule(&mut t, "2026-01-06", false).unwrap();
    assert_eq!(t.skipped_instances, ["2026-01-04"]);
    assert!(t.recurrence.as_ref().unwrap().contains("20260106T090000Z"));
    assert!(move_pattern(&mut t, "A", day(), "2026-01-05T11:00").unwrap().is_none());
    assert!(t.recurrence.as_ref().unwrap().contains("110000Z"));
    assert!(move_pattern(&mut t, "A", day(), "2026-01-09").unwrap().is_some());
}
