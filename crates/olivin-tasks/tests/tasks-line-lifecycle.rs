use chrono::{NaiveDate, TimeDelta};
use olivin_core::VaultPath;
use olivin_tasks::{
    Dialect::*,
    Priority, Status, StatusSet, StatusType, TaskLine,
    line::{self, DateCommand, DateField::*, Postpone, Settings},
};

#[cfg(test)]
fn day(text: &str) -> NaiveDate {
    text.parse().unwrap()
}
#[cfg(test)]
fn task(text: &str) -> TaskLine {
    line::parse(text, Emoji, "").unwrap()
}

#[test]
fn markers_quotes_and_callouts() {
    for prefix in ["", "   ", "\t", "> ", " > > ", ">\t  ", ">> "] {
        for marker in ["- ", "+ ", "* ", "17. ", "012) ", "1.   ", "-\t"] {
            let raw = format!("{prefix}{marker}[💡] **Callout** [[A|B]] [label](url) ^here");
            let t = task(&raw);
            assert_eq!(t.prefix, prefix);
            assert_eq!(t.marker, marker);
            assert_eq!(line::write(&t, Emoji), raw);
        }
    }
    for raw in [
        "- prose",
        "[ ] empty",
        "- [ab] word",
        "[^note]: - [ ] test",
        "<!-- - [ ] test -->",
        "```\n- [ ] test",
        "- [ ]inline",
        "1 [ ] test",
    ] {
        assert!(line::parse(raw, Emoji, "").is_none())
    }
}

#[test]
fn all_timed_fields_keep_their_own_minutes_when_switching_dialects() {
    let emoji = "- [ ] 计划 🧭 ⏱️ 2h5m ➕ 2024-02-29 00:00 🛫 2024-02-29 08:15 ⏳ 2024-02-29 09:30 📅 2024-02-29 12:00 ❌ 2024-02-29 20:40 ✅ 2024-02-29 23:59 ^ref";
    let dv = "- [ ] 计划 🧭 [estimate:: 2h5m] [created:: 2024-02-29T00:00] [start:: 2024-02-29T08:15] [scheduled:: 2024-02-29T09:30] [due:: 2024-02-29T12:00] [cancelled:: 2024-02-29T20:40] [completion:: 2024-02-29T23:59] ^ref";
    let t = task(emoji);
    assert_eq!(t.times.len(), 6);
    assert_eq!(t.estimate, Some(125));
    assert_eq!(line::write(&t, Dataview), dv);
    assert_eq!(line::parse(dv, Dataview, ""), Some(t.clone()));
    assert_eq!(line::write(&t, Emoji), emoji);
}

#[test]
fn estimate_minutes_round_trip_at_the_numeric_boundary() {
    for minutes in [0, 59, 60, 61, u32::MAX] {
        assert_eq!(line::parse_estimate(&line::format_estimate(minutes)), Some(minutes));
    }
    for bad in ["", "-1m", "1h2", "71582788h16m", "4294967295h"] {
        assert_eq!(line::parse_estimate(bad), None, "{bad}");
    }
}

#[test]
fn dialect_round_trips_and_field_order() {
    let raw = "  - [ ] Do exercises #todo #health 🆔 abcdef ⛔ 123456,abc123 🔼 🔁 every day when done 🏁 delete ➕ 2023-07-01 🛫 2023-07-02 ⏳ 2023-07-03 📅 2023-07-04 ❌ 2023-07-06 ✅ 2023-07-05 ^dcf64c";
    let t = task(raw);
    assert_eq!(line::write(&t, Emoji), raw);
    let dv = "  - [ ] Do exercises #todo #health [id:: abcdef] [dependsOn:: 123456,abc123] [priority:: medium] [repeat:: every day when done] [onCompletion:: delete] [created:: 2023-07-01] [start:: 2023-07-02] [scheduled:: 2023-07-03] [due:: 2023-07-04] [cancelled:: 2023-07-06] [completion:: 2023-07-05] ^dcf64c";
    assert_eq!(line::write(&t, Dataview), dv);
    assert_eq!(line::parse(dv, Dataview, "").unwrap(), t);
    assert_eq!(line::parse(dv, Emoji, "").unwrap(), t);
    assert_eq!(line::parse(raw, Dataview, "").unwrap(), t);
    assert_eq!(line::dialect(dv, Emoji), Dataview);
    assert_eq!(line::dialect(raw, Dataview), Emoji);
    assert_eq!(line::dialect("- [ ] plain", Dataview), Dataview);
    let dv = "- [ ] Work [extra:: old data] (due:: 2026-02-14) #A (other:: x) #B";
    let t = line::parse(dv, Dataview, "").unwrap();
    assert_eq!(t.unknown, ["[extra:: old data]", "(other:: x)"]);
    assert_eq!(t.description, "Work #A #B");
    assert_eq!(t.due, Some(day("2026-02-14")));
    assert_eq!(line::parse(&line::write(&t, Dataview), Dataview, ""), Some(t));
    let t = task("- [ ] Work #alpha 📅 2026-02-14 #beta ⏫ #gamma/one");
    assert_eq!(line::tags(&t).collect::<Vec<_>>(), ["#alpha", "#beta", "#gamma/one"]);
    assert_eq!(line::tags(&task("- [ ] #12.34 #123 #🏷/thing")).collect::<Vec<_>>(), ["#12", "#123", "#🏷/thing"]);
    assert_eq!(t.priority, Priority::High);
    assert!(t.due.is_some());
    let raw = "- [ ] Work 📅 2026-02-14 inline [[Two words]] #tag ⏫ more ^block";
    let mut parsed = task(raw);
    assert_eq!(parsed.due, Some(day("2026-02-14")));
    assert_eq!(line::write(&parsed, Emoji), raw);
    parsed.due = Some(day("2026-02-15"));
    assert_eq!(line::write(&parsed, Emoji), raw.replace("14", "15"));
    let t = task("- [ ] Work 📅 2026-02-14 12:00");
    let dv = "- [ ] Work [due:: 2026-02-14T12:00]";
    assert_eq!(line::write(&t, Dataview), dv);
    assert_eq!(task(dv), t);
    let options = Settings { stamp_time: true, stamp_created: true, ..Default::default() };
    let today = day("2026-02-14");
    let t = line::create("Timed", "", today, &options);
    assert!(t.times.contains_key(&Created));
    for (status, field) in [('x', Done), ('-', Cancelled)] {
        let closed = line::set_status(&t, status, &StatusSet::default(), today, &options);
        assert!(closed[0].times.contains_key(&field));
        assert_eq!(task(&line::write(&closed[0], Emoji)), closed[0]);
    }
}

#[test]
fn linked_dates_in_both_dialects() {
    for (dialect, raw) in [(Emoji, "- [ ] Work 📅 [[2026-02-14]]"), (Dataview, "- [ ] Work [due:: [[2026-02-14]]]")] {
        let t = task(raw);
        assert_eq!(t.due, Some(day("2026-02-14")));
        assert_eq!(line::write_formatted(&t, dialect, true), raw);
        assert_eq!(line::write(&t, dialect), raw.replace("[[2026-02-14]]", "2026-02-14"));
    }
}

#[test]
fn filter_creation_and_filename_dates() {
    let today = day("2026-03-05");
    let t = line::create("first\nsecond", "#t.*", today, &Settings { stamp_created: true, ..Settings::default() });
    assert_eq!(t.created, Some(today));
    assert_eq!(line::display_description(&t, "#t.*"), "first second");
    assert!(line::parse("- [ ] #task", Emoji, "#t.*").is_none());
    assert_eq!(line::parse(&line::write(&t, Emoji), Emoji, "#t.*").unwrap(), t);
    for (name, format, date) in
        [("2024-W49.md", "YYYY-[W]ww", "2024-12-02"), ("March 5th 2026.md", "MMMM Do YYYY", "2026-03-05")]
    {
        assert_eq!(line::inferred_schedule(&t, &VaultPath::new(name).unwrap(), "", format), Some(day(date)));
    }
    for path in ["a/b/20260305 notes.md", "a/b/日2026-03-05.md", "a/Mar 5 2026.md"] {
        let p = VaultPath::new(path).unwrap();
        assert_eq!(line::inferred_schedule(&t, &p, "x, a", "MMM D YYYY"), Some(today));
        assert_eq!(line::inferred_schedule(&t, &p, "ab", ""), None);
        assert_eq!(line::inferred_schedule(&TaskLine { start: Some(today), ..t.clone() }, &p, "", ""), None);
    }
}

#[test]
fn cycles_unknowns_collections_and_report() {
    let mut set = StatusSet::default();
    let today = day("2024-12-01");
    let toggle = |t: &TaskLine, set: &StatusSet| line::toggle(t, set, today, &Settings::default());
    for (symbol, next) in [(' ', 'x'), ('x', ' '), ('/', 'x'), ('-', ' '), ('?', 'x')] {
        assert_eq!(set.next(symbol), next)
    }
    let mut t = task("- [?] test");
    let done = toggle(&t, &set);
    assert_eq!(done[0].done, Some(today));
    assert_eq!(toggle(&done[0], &set)[0].done, None);
    let cancelled = line::set_status(&t, '-', &set, today, &Settings::default());
    assert_eq!(cancelled[0].cancelled, Some(today));
    assert_eq!(toggle(&cancelled[0], &set)[0].cancelled, None);
    set.add_unknown(['?', '?', '/']);
    assert_eq!(set.statuses.len(), 5);
    set.configure(Status { symbol: '?', next: '?', kind: StatusType::OnHold, name: "Waiting".into() }).unwrap();
    assert!(set.kind('?').is_open());
    assert_eq!(toggle(&t, &set), vec![t.clone()]);
    set.configure(Status { symbol: '?', next: 'x', kind: StatusType::NonTask, name: "Info".into() }).unwrap();
    t.due = Some(today);
    t.recurrence = Some("every day".into());
    let bypass = toggle(&t, &set);
    assert_eq!(bypass.len(), 1);
    assert_eq!(bypass[0].done, None);
    set.reset();
    assert_eq!(set, StatusSet::default());
    for (name, count) in [
        ("AnuPpuccin", 28),
        ("Aura", 19),
        ("Border", 20),
        ("Ebullientworks", 8),
        ("ITS", 38),
        ("LYT Mode", 22),
        ("Minimal", 22),
        ("SlRvb", 38),
        ("Things", 22),
    ] {
        let set = StatusSet::collection(name).unwrap();
        assert_eq!(set.statuses.len(), count, "{name}");
        let report = set.report(today.and_hms_opt(1, 2, 3).unwrap(), "#task");
        for piece in ["2024-12-01 01:02:03", "```mermaid", "- [x] #task", "IN_PROGRESS", "```tasks"] {
            assert!(report.contains(piece))
        }
    }
}

#[test]
fn planned_completion_anchors_and_deletion() {
    let set = StatusSet::default();
    let today = day("2024-02-10");
    let mut settings = Settings::default();
    let mut t = task("- [ ] work 🆔 a ⛔ b 🔁 every month 🛫 2024-01-28 ⏳ 2024-01-30 📅 2024-01-31 ^work");
    let lines = line::toggle(&t, &set, today, &settings);
    assert_eq!(lines.len(), 2);
    let next = &lines[0];
    assert_eq!(lines[1].done, Some(today));
    assert_eq!(next.due, Some(day("2024-02-29")));
    assert_eq!(next.start, Some(day("2024-02-26")));
    assert_eq!(next.scheduled, Some(day("2024-02-28")));
    assert!(next.id.is_none() && next.depends_on.is_empty() && next.block_id.is_none());
    settings.successor_below = true;
    settings.stamp_created = true;
    settings.stamp_done = false;
    t.recurrence = Some("every month when done".into());
    let lines = line::toggle(&t, &set, today, &settings);
    assert_eq!(lines[0].done, None);
    assert_eq!(lines[1].created, Some(today));
    assert_eq!(lines[1].due, Some(day("2024-03-10")));
    t.due = None;
    t.on_completion = Some("delete".into());
    let lines = line::toggle(&t, &set, today, &settings);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].start, Some(day("2024-03-08")));
    settings.remove_scheduled = true;
    let lines = line::toggle(&t, &set, today, &settings);
    assert_eq!(lines[0].start, Some(day("2024-03-10")));
    assert_eq!(lines[0].scheduled, None);
    t.start = None;
    assert_eq!(line::toggle(&t, &set, today, &settings)[0].scheduled, Some(day("2024-03-10")));
    t.scheduled = None;
    assert!(line::toggle(&t, &set, today, &settings).is_empty());
    let invalid = task("- [ ] Work 🔁 every day 🛫 2024-02-20 📅 2024-02-30");
    assert_eq!(line::toggle(&invalid, &set, today, &settings).len(), 1);
}

#[test]
fn successor_status_follows_transitions() {
    let mut set = StatusSet::default();
    let t = task("- [ ] work 🔁 every day 📅 2024-01-01");
    set.add_unknown(['?']);
    for (direct, progress_next, cancel_next, want) in
        [('/', '?', '/', '/'), ('-', '?', '/', '?'), ('-', 'x', '/', '/'), ('-', 'x', '-', ' ')]
    {
        for s in &mut set.statuses {
            s.next = match s.symbol {
                'x' => direct,
                '/' => progress_next,
                '-' => cancel_next,
                _ => 'x',
            }
        }
        assert_eq!(line::toggle(&t, &set, day("2024-02-01"), &Settings::default())[0].status, want);
    }
}

#[test]
fn priorities_and_all_date_commands() {
    let today = day("2025-01-01");
    let statuses = StatusSet::default();
    let mut t = task("- [ ] work");
    for _ in 0..6 {
        t = line::priority_up(&t)
    }
    assert_eq!(t.priority, Priority::Highest);
    for priority in
        [Priority::Highest, Priority::High, Priority::Medium, Priority::Normal, Priority::Low, Priority::Lowest]
    {
        assert_eq!(t.priority, priority);
        for dialect in [Emoji, Dataview] {
            assert_eq!(line::parse(&line::write(&t, dialect), dialect, "").unwrap(), t)
        }
        t = line::priority_down(&t);
    }
    assert_eq!(t.priority, Priority::Lowest);
    for field in [Due, Start, Scheduled, Created, Done, Cancelled] {
        let change = |t: &TaskLine, c| line::change_date(t, field, c, &statuses);
        t.status = ' ';
        if matches!(field, Done | Cancelled) {
            assert_eq!(change(&t, DateCommand::Set(today)), t);
            t.status = if field == Done { 'x' } else { '-' }
        }
        let other = if matches!(field, Done | Cancelled | Created) {
            today.pred_opt().unwrap()
        } else {
            today.succ_opt().unwrap()
        };
        let added = change(&t, DateCommand::Add(other));
        assert_eq!(field.get(&added), Some(other));
        assert_eq!(change(&added, DateCommand::Add(today)), added);
        let set = change(&added, DateCommand::Set(today));
        assert_eq!(field.get(&set), Some(today));
        for n in [-7, -1, 1, 7] {
            assert_eq!(field.get(&change(&set, DateCommand::Shift(n))), Some(today + TimeDelta::days(n.into())))
        }
        assert_eq!(change(&set, DateCommand::Remove), t);
    }
}

#[test]
fn postpone_precedence_and_visibility() {
    let set = StatusSet::default();
    let today = day("2024-01-10");
    let mut t = task("- [ ] work 🛫 2024-01-01 ⏳ 2024-01-10 📅 2024-01-23");
    for (mode, f, target) in [
        (Postpone::DueFirst, Due, "2024-01-24"),
        (Postpone::ScheduledFirst, Scheduled, "2024-01-11"),
        (Postpone::StartFirst, Start, "2024-01-11"),
    ] {
        assert_eq!(line::postpone_target(&t, &set, today, mode), Some((f, day(target))));
        assert_eq!(f.get(&line::postpone(&t, &set, today, Postpone::Only(f)).unwrap()), Some(day(target)));
    }
    t.due = None;
    assert!(line::postpone(&t, &set, today, Postpone::Only(Due)).is_none());
    t.status = 'x';
    assert!(line::postpone(&t, &set, today, Postpone::DueFirst).is_none());
    let invalid = task("- [ ] Work ➕ 2024-02-31 📅 2024-02-14");
    assert!(line::postpone(&invalid, &set, today, Postpone::DueFirst).is_none());
}

#[test]
fn duplicate_fields_survive_round_trip_but_are_not_suggested_again() {
    let t = task("- [ ] Work ⏫ 🔽 📅 2026-01-02 📅 2026-01-03 🔁 every day ⛔ a 🏁 keep");
    assert_eq!(t.unknown, ["⏫", "📅 2026-01-02"]);
    assert!(line::write(&t, Emoji).contains("📅 2026-01-02"));
    assert!(line::postpone(&t, &StatusSet::default(), day("2026-01-01"), Postpone::DueFirst).is_some());
    for key in ["repeat", "dependsOn", "onCompletion"] {
        assert!(line::suggestions(&t, Dataview, key, 1, 10).is_empty());
    }
    assert_eq!(task("- [ ] text [a(b:: v]").description, "text [a(b:: v]");
}

#[test]
fn custom_status_requires_name_and_appears_in_report() {
    let mut set = StatusSet::default();
    let mut status = Status { symbol: '~', next: 'x', kind: StatusType::OnHold, name: " ".into() };
    assert!(set.configure(status.clone()).is_err());
    status.name = "Waiting".into();
    set.configure(status).unwrap();
    assert!(set.report(day("2026-01-01").and_hms_opt(0, 0, 0).unwrap(), "").contains("ON_HOLD"));
    assert!(StatusSet::collection("no such collection").is_none());
}

#[test]
fn strftime_file_dates_and_unsupported_stamp_and_postpone_targets() {
    let mut t = task("- [ ] work");
    let today = day("2026-01-05");
    assert_eq!(line::inferred_schedule(&t, &VaultPath::new("05_01_2026.md").unwrap(), "", "%d_%m_%Y"), Some(today));
    assert!(line::inferred_schedule(&t, &VaultPath::new("bad 21xx.md").unwrap(), "", "Do MMM YYYY").is_none());
    Settings::default().stamp(&mut t, Due, today);
    assert!(t.due.is_none());
    assert!(line::postpone(&t, &StatusSet::default(), today, Postpone::Only(Created)).is_none());
}

#[test]
fn dependency_rejects_duplicate_identity_and_transitive_cycles() {
    let tasks = [task("- [ ] A 🆔 a"), task("- [ ] B 🆔 b ⛔ a"), task("- [ ] C 🆔 c ⛔ b")];
    assert!(line::dependency(&tasks, 0, 0, true).is_err());
    assert!(line::dependency(&tasks, 2, 0, true).is_err());
    assert_eq!(line::dependency(&tasks, 0, 1, true).unwrap().1, tasks[1]);
    let duplicate = [tasks[0].clone(), tasks[0].clone(), task("- [ ] D")];
    assert!(line::dependency(&duplicate, 0, 2, true).is_err());
}

#[test]
fn dependencies_and_suggestions() {
    let tasks = [task("- [ ] Write the Report"), task("- [ ] Read 🆔 t00001")];
    let (a, b) = line::dependency(&tasks, 0, 1, true).unwrap();
    assert_eq!(a.id.as_deref(), Some("t00002"));
    assert!(line::blocks(&a, &b, &StatusSet::default()));
    let tasks = [a, b];
    assert!(line::dependency(&tasks, 1, 0, true).is_err());
    assert!(line::dependency(&tasks, 0, 1, false).unwrap().1.depends_on.is_empty());
    assert_eq!(line::dependency_matches(&tasks, "REP wri"), [&tasks[0]]);
    let suggest = |key, term| line::value_suggestions(key, term, day("2026-03-02"), &tasks, &StatusSet::default(), 3);
    assert_eq!(suggest("dependsOn", "t00001, WRI"), ["t00001,t00002"]);
    assert_eq!(suggest("📅", "tom"), ["2026-03-03"]);
    assert_eq!(suggest("repeat", "month"), ["every month"]);
    assert_eq!(suggest("repeat", "every 2 weeks"), ["every 2 weeks"]);
    assert_eq!(suggest("due", "tomorrow"), ["2026-03-03"]);
    assert!(suggest("unknown", "query").is_empty());
    assert_eq!(suggest("🆔", ""), ["t00003"]);
    assert!(line::suggestions(&tasks[0], Emoji, "du", 3, 2).is_empty());
    assert_eq!(line::suggestions(&tasks[0], Emoji, "du", 2, 1), ["⏳"]);
    assert_eq!(line::suggestions(&task("- [ ] Work 📅 2024-01-01"), Dataview, "du", 1, 5), ["scheduled:: "]);
}
