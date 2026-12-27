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
fn mapped_series_history_and_dependency_gaps_survive_a_title_edit() {
    let map = FieldMap([("title".into(), "Überschrift".into())].into());
    let mut task = TaskNote {
        title: "计划 🗓".into(),
        scheduled: Some("2024-02-29T23:59".into()),
        recurrence: Some("FREQ=YEARLY".into()),
        complete_instances: vec!["2024-02-29".into()],
        skipped_instances: vec!["2028-02-29".into()],
        blocked_by: vec![Dependency {
            uid: "[[Plan v.2]]".into(),
            reltype: "STARTTOSTART".into(),
            gap: Some("PT1H".into()),
        }],
        ..Default::default()
    };
    let original = write(&task, &map, "");
    assert!(original.contains("Überschrift:"));
    assert_eq!(read(&original, &map), task);
    task.title = "Plan v.2".into();
    let saved = write_named(&task, &path("Plan v.2.md"), &map, &original);
    assert!(!saved.contains("Überschrift:"));
    task.title.clear();
    assert_eq!(read(&saved, &map), task);
}

#[test]
fn capture_assigns_meridiem_times_to_the_correct_dates_and_reports_byte_spans() {
    let text = "📚 Üben 12 am scheduled tomorrow due übermorgen at 12 pm\r\n#literal tomorrow";
    let captured = parse(text, &CaptureSettings::default(), day());
    assert_eq!(captured.task.title, "📚 Üben");
    assert_eq!(captured.task.scheduled.as_deref(), Some("2026-01-06T00:00"));
    assert_eq!(captured.task.due.as_deref(), Some("2026-01-07T12:00"));
    assert_eq!(captured.details, "#literal tomorrow");
    let words: Vec<_> =
        captured.spans.iter().map(|(range, _)| text.get(range.clone()).expect("valid capture span")).collect();
    assert_eq!(words, ["12 am", "scheduled tomorrow", "due übermorgen", "at 12 pm"]);
}

#[test]
fn invalid_clocks_and_overflowing_estimates_stay_in_the_title() {
    let text = "Review 24:00 13pm 4294967295h";
    let c = parse(text, &CaptureSettings::default(), day());
    assert_eq!(c.task.title, text);
    assert!(c.spans.is_empty());
}

#[test]
fn recurrence_count_skips_nonexistent_month_ends_and_leap_days() {
    for (start, freq, expected) in [
        ("2024-01-31", "MONTHLY", ["2024-01-31", "2024-03-31", "2024-05-31"]),
        ("2024-02-29", "YEARLY", ["2024-02-29", "2028-02-29", "2032-02-29"]),
    ] {
        let rule = Rule::parse(&format!("FREQ={freq};COUNT=3"), Some(start)).unwrap();
        let actual = rule.occurrences(start.parse().unwrap(), "2040-12-31".parse().unwrap(), 10);
        assert_eq!(actual.iter().map(|dt| dt.date().to_string()).collect::<Vec<_>>(), expected);
    }
}

#[test]
fn date_only_until_includes_the_last_timed_occurrence_after_exclusions() {
    let rule = Rule::parse("FREQ=DAILY;UNTIL=20260106\r\nEXDATE:20260105", Some("2026-01-01T23:59")).unwrap();
    let dates = rule.occurrences(day(), "2026-01-10".parse().unwrap(), 5);
    assert_eq!(dates, [day().succ_opt().unwrap().and_hms_opt(23, 59, 0).unwrap()]);
    assert!(rule.occurrences(day(), day(), 0).is_empty());
}

#[test]
fn invalid_recurrence_dates_identify_the_broken_field() {
    for (rule, error) in [
        ("DTSTART:20260229\nRRULE:FREQ=DAILY", "Invalid DTSTART"),
        ("FREQ=DAILY;UNTIL=20260229", "Invalid UNTIL"),
        ("FREQ=DAILY\nEXDATE:20260431", "Invalid recurrence date"),
    ] {
        assert_eq!(Rule::parse(rule, Some("2026-01-01")).unwrap_err(), error);
    }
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

#[test]
fn typed_custom_fields_share_one_group() {
    let mut p = Preferences::default();
    p.create.sync_custom(&["approved".into()]);
    p.create.sync_custom(&["approved".into(), "day".into()]);
    assert_eq!(p.create.groups, [("custom".into(), vec!["approved".into(), "day".into()])]);
    assert_eq!(FieldKind::Boolean.parse("false"), Some(json!(false)));
    assert_eq!(FieldKind::Date.parse("2026-02-29"), None);
    assert_eq!(FieldKind::Date.parse("2028-02-29"), Some(json!("2028-02-29")));
    assert_eq!(FieldKind::List.parse(" α, ,β,"), Some(json!(["α", "β"])));
    assert_eq!(p.display("2026-01-05T13:15", true).unwrap(), "Jan 5 13:15");
    assert_eq!(p.display("2026-01-05", false).unwrap(), "Jan 5, 2026");
}

#[test]
fn invalid_or_unchanged_front_matter_is_never_reformatted() {
    let map = FieldMap::default();
    let edited = series();
    for yaml in ["x: .inf", "x: 1\n---\ny: 2", "[a, b]"] {
        assert_eq!(write(&edited, &map, yaml), yaml);
        assert!(convert_existing(yaml, "", &map, &edited, None).is_none());
    }
    let yaml = "title: 'α' # keep\r\n";
    assert_eq!(write(&read(yaml, &map), &map, yaml), yaml);
    assert_eq!(read(&write(&edited, &map, "null"), &map), edited);
}

#[test]
fn defaults_merge_projects_and_preserve_explicit_values() {
    let mut t = series();
    t.priority = "high".into();
    t.projects.push("A".into());
    let mut d = Defaults {
        fields: TaskNote { projects: vec!["A".into(), "B".into()], ..Default::default() },
        scheduled: DefaultDay::Today,
        due: DefaultDay::None,
        projects_only_if_empty: false,
    };
    d.fields.extra.insert("effort".into(), json!(2));
    d.apply(&mut t, day());
    assert_eq!(t.projects, ["A", "B"]);
    assert_eq!(t.extra.get("effort"), Some(&json!(2)));
    assert_eq!(t.scheduled, series().scheduled);
    assert_eq!(t.due, series().due);
    let mut blank = TaskNote::default();
    d.apply(&mut blank, day());
    assert_eq!(blank.scheduled.as_deref(), Some("2026-01-05"));
    assert!(blank.due.is_none());
}

#[test]
fn template_metadata_and_unicode_filename_limits() {
    let mut task = series();
    task.projects.push("[[Work/Goal.md|alias]]".into());
    task.priority = "high".into();
    let current = path("Inbox/Source.md");
    let tpl = Template {
        task: &task,
        current: Some(&current),
        now: now().fixed_offset(),
        filename: "",
        details: "",
        uuid: uuid::Uuid::nil(),
        variables: [("icsEventTitle".into(), "Team Call".into())].into(),
    };
    assert_eq!(
        tpl.render("{{icsEventTitle}} {{icsEventTitleCamel}} {{zettel}} {{titleBad}}", false),
        "Team Call teamCall 260105xc0 "
    );
    assert_eq!(tpl.render("{{currentNotePath}} {{projectFilePath}} {{project}} {{statusShort}}{{priorityShort}} {{scheduled}} {{dueDate}}",false),"Inbox Work/Goal Goal OH 2026-01-05 2026-01-07");
    assert!(tpl.destination("", "?:", &Default::default()).is_none());
    assert_eq!(tpl.destination("", &"猫".repeat(80), &Default::default()).unwrap().stem(), "猫".repeat(73));
}

#[test]
fn series_cannot_be_completed_or_repeated_like_a_single_note() {
    let mut t = series();
    let mut choices = statuses();
    choices.iter_mut().find(|c| c.value == "open").unwrap().next = Some("done".into());
    assert_eq!(next_status(&choices, "open").unwrap().value, "done");
    assert!(!complete(&mut t, day(), &choices));
    assert!(repeat(&mut t, "", &choices, "open", true).is_none());
    assert_eq!(t, series());
}

#[test]
fn archive_in_place_toggles_tag_without_duplicating_attachments() {
    let mut t = TaskNote::default();
    assert!(attach(&mut t, &path("a.png"), &["png"]));
    assert!(!attach(&mut t, &path("a.png"), &["png"]));
    for archived in [true, true, false] {
        let plan = archive(&path("A.md"), &t, "body", archived, None, Some("old")).unwrap();
        assert_eq!(plan.before, plan.after);
        t = plan.task;
        assert_eq!(t.tags.len(), usize::from(archived));
    }
}

#[test]
fn link_only_conversion_uses_filename_and_merges_tags() {
    let s = CaptureSettings::default();
    assert!(convert("- [ ]   ", &s, day(), false).is_none());
    let c = convert("- [ ] [[Work/Goal|note]]", &s, day(), false).unwrap();
    assert_eq!(c.task.title, "Goal");
    let defaults = TaskNote { tags: vec!["x".into(), "y".into()], ..Default::default() };
    let map = FieldMap::default();
    let (yaml, body) = convert_existing("tags: [x]", "", &map, &defaults, Some(&c)).unwrap();
    assert_eq!(read(&yaml, &map).tags, ["x", "y"]);
    assert!(!body.starts_with('\n'));
}

#[test]
fn capture_defaults_to_next_weekday_and_replaces_clock() {
    let s = CaptureSettings { default_scheduled: true, ..Default::default() };
    let t = parse("Call next Monday at 1pm at 2pm high priority every 2 weeks +https://example.org/a", &s, day()).task;
    assert_eq!(t.scheduled.as_deref(), Some("2026-01-12T14:00"));
    assert_eq!(t.priority, "high");
    assert_eq!(t.projects, ["https://example.org/a"]);
    assert_eq!(t.recurrence.as_deref(), Some("FREQ=WEEKLY;INTERVAL=2"));
    assert_eq!(parse("Call noon", &s, day()).task.scheduled.as_deref(), Some("2026-01-05T12:00"));
    assert_eq!(parse("Call February 31", &s, day()).task.title, "Call February 31");
}

#[test]
fn skip_materialization_strips_external_identity() {
    let mut t = series();
    t.extra.insert("occurrence_materialization".into(), json!("on_completion"));
    assert!(!generate_next(&t, Action::Skip));
    t.extra.insert("occurrence_next_trigger".into(), json!("completion_or_skip"));
    assert!(generate_next(&t, Action::Skip));
    let external = ["googleId", "microsoftId", "icsEventId", "id"];
    for k in external {
        t.extra.insert(k.into(), json!(1));
    }
    let child = materialize(&t, "A", day(), "2026-01-05");
    assert!(external.iter().all(|k| !child.extra.contains_key(*k)));
}

#[test]
fn completion_anchor_adds_missing_start_and_can_clear_history() {
    let mut t = series();
    t.recurrence = Some("FREQ=DAILY".into());
    t.recurrence_anchor = Some("completion".into());
    record(&mut t, day(), Action::Complete, &statuses(), false, false).unwrap();
    assert!(t.recurrence.as_ref().unwrap().starts_with("DTSTART:20260105"));
    record(&mut t, day(), Action::Clear, &statuses(), false, false).unwrap();
    assert!(t.complete_instances.is_empty());
}

#[test]
fn returning_to_original_day_clears_override_and_off_pattern_history() {
    let mut t = series();
    reschedule(&mut t, "2026-01-09", false).unwrap();
    reschedule(&mut t, "2026-01-05", false).unwrap();
    assert!(!t.extra.contains_key("recurrence_original_date"));
    t.scheduled = Some("2026-01-10".into());
    t.skipped_instances.push("2026-01-06".into());
    reschedule(&mut t, "2026-01-06", false).unwrap();
    assert!(t.skipped_instances.is_empty());
    record(&mut t, "2026-01-12".parse().unwrap(), Action::Skip, &statuses(), false, false).unwrap();
    assert_eq!(t.skipped_instances.len(), 1);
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
    let rule=Rule::parse("DTSTART:20260101\nRRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;UNTIL=20260331\nEXDATE:20260227,20260430\nRDATE:20260228",None).unwrap();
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

#[test]
fn a_change_of_one_field_leaves_the_other_lines_as_they_are() {
    let map = FieldMap::default();
    let yaml = "# mine\ntitle: 'α'\nzip: 01234\nstatus: open # now\nversion: 1.10\n\n# people\ntags:\n- task\n- a\n# end\ncost: 2\n";
    let mut t = read(yaml, &map);
    t.status = "done".into();
    assert_eq!(write(&t, &map, yaml), yaml.replace("open", "done"));
    assert_eq!(write(&t, &map, &yaml.replace('\n', "\r\n")), yaml.replace("open", "done").replace('\n', "\r\n"));

    t.tags.push("b".into());
    t.due = Some("2026-01-20".into());
    let updated = write(&t, &map, yaml);
    for kept in ["# mine\n", "zip: 01234\n", "version: 1.10\n\n# people\n", "# end\ncost: 2\n"] {
        assert!(updated.contains(kept), "{updated}");
    }
    assert_eq!(read(&updated, &map), t);

    // A front matter in braces has no lines of its own for a key.
    let mut t = read("{title: a, status: open}", &map);
    t.status = "done".into();
    assert_eq!(read(&write(&t, &map, "{title: a, status: open}"), &map), t);
}

#[test]
fn a_rule_without_a_start_keeps_the_time_of_the_task() {
    for rule in ["FREQ=DAILY", "DTSTART:20260105;FREQ=DAILY"] {
        let mut t = series();
        t.recurrence = Some(rule.into());
        t.recurrence_anchor = Some("completion".into());
        record(&mut t, day(), Action::Complete, &statuses(), false, false).unwrap();
        assert_eq!(t.scheduled.as_deref(), Some("2026-01-06T09:00"), "{rule}");
        record(&mut t, "2026-01-06".parse().unwrap(), Action::Complete, &statuses(), false, false).unwrap();
        assert_eq!(t.scheduled.as_deref(), Some("2026-01-07T09:00"), "{rule}");
    }
}

#[test]
fn ordinary_words_are_no_dates_unless_a_field_names_them() {
    for text in
        ["Ask if we may start", "Notes from march", "He sat in the sun", "Read the tm manual", "Work on may plans"]
    {
        let c = parse(text, &CaptureSettings::default(), day());
        assert_eq!(c.task.title, text);
        assert!(c.spans.is_empty(), "{text}: {:?}", c.spans);
    }
    for (text, due) in [("Pay due sat", "2026-01-10"), ("Pay tomorrow", "2026-01-06"), ("Pay by we", "2026-01-10")] {
        let c = parse(text, &CaptureSettings::default(), day());
        assert_eq!(c.task.title, "Pay");
        assert_eq!(c.task.due.or(c.task.scheduled).as_deref(), Some(due), "{text}");
    }
}
