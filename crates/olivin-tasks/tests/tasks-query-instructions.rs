#![cfg(test)]

use chrono::NaiveDate;
use olivin_core::VaultPath;
use olivin_tasks::{Priority, TaskLine, query::*};
use serde_json::json;

fn today() -> NaiveDate {
    "2025-03-03".parse().unwrap()
}
fn defaults() -> Defaults {
    Defaults { today: today(), file: VaultPath::new("A/B/Home.md"), ..Defaults::default() }
}
fn item(line: usize, description: &str) -> TaskItem {
    let mut item = TaskItem::new(
        TaskLine { description: description.into(), status: ' ', marker: "- ".into(), ..TaskLine::default() },
        defaults().file.unwrap(),
        line,
    );
    item.heading = Some("Work".into());
    item
}
fn query(text: &str) -> Query {
    parse(text, &defaults()).unwrap()
}
fn ids(text: &str, tasks: &[TaskItem]) -> Vec<usize> {
    query(text)
        .run(tasks, &Context::default())
        .groups
        .iter()
        .flat_map(|group| group.rows.iter().map(|row| row.item.line))
        .collect()
}

#[test]
fn estimate_comparisons_distinguish_zero_from_missing() {
    let mut tasks = [item(1, "A"), item(2, "B"), item(3, "C")];
    tasks[0].task.estimate = Some(0);
    tasks[1].task.estimate = Some(60);
    for (condition, expected) in [
        ("has estimate", &[1, 2][..]),
        ("no estimate", &[3]),
        ("estimate is 0m", &[1]),
        ("estimate is not 0m", &[2]),
        ("estimate below 1h", &[1]),
        ("estimate less than 1h", &[1]),
        ("estimate more than 0m", &[2]),
        ("estimate < 1h", &[1]),
        ("estimate > 0m", &[2]),
        ("estimate <= 1h", &[1, 2]),
        ("estimate >= 0m", &[1, 2]),
    ] {
        assert_eq!(ids(condition, &tasks), expected, "{condition}");
    }
}

#[test]
fn sort_and_group_order_follow_the_selected_key_not_source_order() {
    let mut tasks = [item(1, "Zulu #z"), item(2, "Alpha #a")];
    for (t, (key, path)) in tasks.iter_mut().zip([("Z", "Z/Z.md"), ("A", "A/A.md")]) {
        t.task.id = Some(key.into());
        t.heading = Some(key.into());
        t.path = VaultPath::new(path).unwrap();
    }
    tasks[0].task.status = 'x';
    tasks[1].task.priority = Priority::Highest;
    tasks[1].task.recurrence = Some("every day".into());
    for key in ["status", "status.type", "id", "priority", "urgency", "recurring", "path", "filename", "heading"] {
        for action in ["sort by", "group by"] {
            let q = format!("{action} {key}");
            assert_eq!(ids(&q, &tasks), [2, 1], "{q}");
            assert_eq!(ids(&format!("{q} reverse"), &tasks), [1, 2], "{q}");
        }
    }
    for key in ["tags", "root", "folder", "backlink", "recurrence"] {
        assert_eq!(ids(&format!("group by {key}"), &tasks), [2, 1], "{key}");
    }
}

#[test]
fn diagnostics_pair_each_bad_instruction_with_its_cause_in_source_order() {
    let cases = [
        ("show nonsense", "Unknown element nonsense"),
        ("limit -1", "Invalid limit"),
        ("sort by tag 0", "Tag numbers start at 1"),
        ("group by planet", "Unknown key planet"),
        ("sort by due sideways", "Unexpected key modifier sideways"),
        ("status.type is bogus", "Invalid status type"),
        ("estimate about 1h", "Invalid estimate comparison"),
        ("estimate 1d", "Invalid estimate"),
        ("priority is under low", "Invalid priority comparison"),
        ("priority is urgent", "Invalid priority"),
        ("due on 2025-02-29", "Invalid date: 2025-02-29"),
        ("path regex matches abc", "Expected /pattern/flags"),
        ("path regex matches /a/ii", "Invalid regular expression flags"),
        ("(done", "Unclosed Boolean filter"),
        ("(done) AND [done]", "All operands must use the same delimiters"),
        ("heading equals A", "Unknown text operator"),
        ("heading is A", "Expected includes or regex"),
        ("planet includes A", "Unknown filter planet"),
        ("bogus", "Unknown instruction"),
    ];
    let source = cases.map(|(line, _)| line).join("\r\n");
    let errors = parse(&source, &defaults()).unwrap_err();
    assert_eq!(diagnostics(&errors), cases.map(|(line, reason)| format!("{line}: {reason}")).join("\n"));
}

#[test]
fn estimate_round_trip_filter_sort_and_group() {
    use olivin_tasks::{Dialect, line};
    let mut tasks = [item(1, "A"), item(2, "B"), item(3, "C")];
    for (item, (dialect, text)) in
        tasks.iter_mut().zip([(Dialect::Emoji, "- [ ] A ⏱️ 1h30m"), (Dialect::Dataview, "- [ ] B [estimate:: 45m]")])
    {
        item.task = line::parse(text, dialect, "").unwrap();
        assert_eq!(line::write(&item.task, dialect), text);
    }
    assert_eq!(ids("estimate above 1h", &tasks), [1]);
    assert_eq!(ids("sort by estimate", &tasks), [2, 1, 3]);
    assert_eq!(ids("group by estimate", &tasks), [2, 1, 3]);
}

#[test]
fn date_filters_and_sort_use_minutes() {
    let mut tasks = [item(1, "A"), item(2, "B")];
    for (item, hour) in tasks.iter_mut().zip([16, 11]) {
        item.task.due = Some(today());
        item.task
            .times
            .insert(olivin_tasks::line::DateField::Due, chrono::NaiveTime::from_hms_opt(hour, 30, 0).unwrap());
    }
    assert_eq!(ids("due today\nsort by due", &tasks), [2, 1]);
    assert_eq!(ids("due after today 11:30", &tasks), [1]);
    assert_eq!(ids("due on 2025-03-03T11:30", &tasks), [2]);
}

#[test]
fn comments_continuations_and_boolean_precedence() {
    let mut tasks = [item(1, "A"), item(2, "B"), item(3, "B C"), item(4, "D")];
    tasks[3].task.status = 'x';
    assert_eq!(ids("", &tasks), [1, 2, 3, 4]);
    assert_eq!(ids("# {{unknown}}\nNOT {{!ignore this}}done\nDEscription includes \\\n b", &tasks), [2, 3]);
    for (open, close) in [('(', ')'), ('[', ']'), ('{', '}'), ('"', '"')] {
        let expr = "(done) OR (description includes B) AND NOT (description includes C) XOR (done)"
            .replace('(', &open.to_string())
            .replace(')', &close.to_string());
        assert_eq!(ids(&expr, &tasks), [2, 4]);
    }
    assert_eq!(ids("NOT ((done) OR (description includes b))", &tasks), [1]);
    for bad in [
        "(done) AND [not done]",
        "(done",
        "(done) OR",
        "(done) XOR not done",
        "description regex matches /[/",
        "path regex matches /x/ii",
    ] {
        assert!(parse(bad, &defaults()).is_err(), "{bad}");
    }
}

#[test]
fn all_text_operators_and_regex_flags() {
    let mut t = item(1, "Ship #Project #Extra");
    t.task.id = Some("ABC".into());
    t.task.recurrence = Some("every day".into());
    assert_eq!(t.description_without_tags(), "Ship");
    for (field, part) in [
        ("description", "SHIP"),
        ("id", "abc"),
        ("status.name", "TODO"),
        ("recurrence", "EVERY"),
        ("tag", "#proj"),
        ("tags", "#proj"),
        ("path", "home.md"),
        ("filename", "HOME"),
        ("root", "a"),
        ("folder", "b"),
        ("heading", "work"),
    ] {
        let (yes, no) = if field == "tags" { ("include", "do not include") } else { ("includes", "does not include") };
        for (op, pattern, expected) in [
            (yes, part.to_string(), true),
            (no, part.to_string(), false),
            ("regex matches", format!("/(?={part}){part}/ig"), true),
            ("regex does not match", format!("/{part}/i"), false),
        ] {
            let q = format!("{field} {op} {pattern}");
            assert_eq!(!ids(&q, std::slice::from_ref(&t)).is_empty(), expected, "{q}");
        }
    }
    assert_eq!(ids("is recurring\nhas tags", &[t]), [1]);
    assert_eq!(ids("is not recurring\nno tags", &[item(2, "x")]), [2]);
}

#[test]
fn statuses_ids_and_dependencies_use_unfiltered_tasks() {
    let mut tasks = [item(1, "parent"), item(2, "child"), item(3, "closed")];
    tasks[0].task.id = Some("a".into());
    tasks[0].task.status = '/';
    tasks[1].task.depends_on.push("a".into());
    tasks[1].parent = Some(1);
    tasks[2].task.status = '-';
    tasks[2].task.depends_on.push("a".into());
    assert_eq!(ids("done\nstatus.type is CANCELLED", &tasks), [3]);
    assert_eq!(ids("not done\nstatus.type is not IN_PROGRESS", &tasks), [2]);
    assert_eq!(ids("has id\nno depends on\nis blocking\nis not blocked", &tasks), [1]);
    assert_eq!(ids("no id\nhas depends on\nis blocked\nis not blocking", &tasks), [2]);
    assert_eq!(ids("exclude sub-items", &tasks), [1, 3]);
    tasks[0].task.status = 'x';
    assert!(ids("is blocked", &tasks).is_empty());
}

#[test]
fn every_date_presence_invalidity_and_comparison() {
    for field in ["start", "scheduled", "due", "done", "created", "cancelled"] {
        let mut tasks = [item(1, "valid"), item(2, "invalid"), item(3, "absent")];
        ColumnEdit::Date(field.into(), Some(today())).apply(&mut tasks[0]);
        tasks[1].invalid_dates.push(field.into());
        assert_eq!(ids(&format!("has {field} date\nsort by {field}"), &tasks), [2, 1]);
        assert_eq!(ids(&format!("no {field} date"), &tasks), [3]);
        assert_eq!(ids(&format!("{field} date is invalid"), &tasks), [2]);
        assert_eq!(ids(&format!("sort by {field} reverse"), &tasks), [3, 1, 2]);
        let verb = if field == "start" { "starts" } else { field };
        for phrase in [
            "on today",
            "before tomorrow",
            "after yesterday",
            "on or before today",
            "on or after today",
            "in 2025-03-01 2025-03-04",
            "before next week",
            "after last month",
            "in or before 2025-Q1",
            "in or after 2025-W10",
        ] {
            let q = format!("has {field} date\n{verb} {phrase}");
            assert_eq!(ids(&q, &tasks), [1], "{q}");
        }
        if field == "start" {
            assert_eq!(ids("starts before today", &tasks), [3]);
        }
    }
}

#[test]
fn happens_matches_any_but_sorts_by_earliest() {
    let mut tasks = [item(1, "a"), item(2, "b"), item(3, "c")];
    tasks[1].task.due = today().succ_opt();
    tasks[1].task.start = today().pred_opt();
    tasks[0].task.scheduled = Some(today());
    assert_eq!(ids("happens tomorrow", &tasks), [2]);
    assert_eq!(ids("has happens date\nsort by happens", &tasks), [2, 1]);
    assert_eq!(ids("no happens date", &tasks), [3]);
}

#[test]
fn priority_urgency_and_default_order() {
    let mut tasks = [item(1, "a"), item(2, "b"), item(3, "c")];
    tasks[0].task.priority = Priority::High;
    tasks[2].task.status = '/';
    assert_eq!(ids("", &tasks), [3, 1, 2]);
    assert_eq!(ids("priority is above none\npriority is not highest", &tasks), [1]);
    assert_eq!(ids("priority is none\npriority is below medium", &tasks), [3, 2]);
    let task = &mut tasks[0].task;
    for (priority, score) in [
        (Priority::Highest, 9.),
        (Priority::High, 6.),
        (Priority::Medium, 3.9),
        (Priority::Normal, 1.95),
        (Priority::Low, 0.),
        (Priority::Lowest, -1.8),
    ] {
        task.priority = priority;
        assert_eq!(urgency(task, today()), score);
    }
    task.priority = Priority::Low;
    task.start = today().succ_opt();
    task.scheduled = Some(today());
    for (offset, score) in [(-8, 12.), (-7, 12.), (0, 8.8), (7, 5.6), (14, 2.4), (100, 2.4)] {
        task.due = Some(today() + chrono::TimeDelta::days(offset));
        assert!((urgency(task, today()) - score - 2.).abs() < 1e-8);
    }
}

#[test]
fn sort_group_and_view_key_inventory() {
    let tasks = [item(1, "b #x #b"), item(2, "a #x #a")];
    let common = "status status.name status.type id start scheduled created due done cancelled happens priority urgency recurring path filename heading";
    for key in common.split_whitespace().chain(["random", "description", "tag", "tag 2"]) {
        assert_eq!(ids(&format!("sort by {key} reverse"), &tasks).len(), 2);
    }
    for key in common.split_whitespace().chain(["recurrence", "tags", "root", "folder", "backlink"]) {
        for view in ["group by", "view columns by"] {
            let results = query(&format!("{view} {key} reverse")).run(&tasks, &Context::default());
            assert_eq!(results.groups.len(), if key == "tags" { 3 } else { 1 });
        }
    }
    assert_eq!(ids("sort by tag\nsort by tag 2", &tasks), [2, 1]);
    assert_eq!(ids("sort by description reverse", &tasks), [1, 2]);
    assert!(parse("sort by tag 0", &defaults()).is_err());
}

#[test]
fn nested_group_counts_limits_and_column_edits() {
    let mut tasks = [item(1, "a #x #y"), item(2, "b #x"), item(3, "c #z")];
    tasks[0].task.priority = Priority::High;
    for limits in ["limit 2\nlimit groups 1", "limit to 2 tasks\nlimit groups to 1 tasks"] {
        let q = query(&format!("group by heading\ngroup by tags reverse\nshow group count\n{limits}"));
        let r = q.run(&tasks, &Context::default());
        assert_eq!(r.total, 2);
        assert_eq!(r.groups.len(), 2);
        assert_eq!(r.groups[0].headings, ["Work", "#y"]);
        assert_eq!(r.groups[1].count, 1);
    }
    let mut moved = tasks[1].clone();
    let r = query("view list\nview columns by priority").run(&tasks, &Context::default());
    r.groups[0].column_edit.as_ref().unwrap().apply(&mut moved);
    assert_eq!(moved.task.priority, Priority::High);
    assert!(query("view columns by happens").run(&tasks, &Context::default()).groups[0].column_edit.is_none());
    assert!(query("view columns by due\nview list").layout.columns.is_none());
}

#[test]
fn layout_switches_and_query_file_defaults() {
    let mut d = defaults();
    d.count_at_top = true;
    add_file_defaults(&mut d.properties);
    for key in d.properties.keys().filter_map(|k| k.strip_prefix("TQ_show_")) {
        let field = key.replace('_', " ");
        assert!(!query(&format!("hide {field}")).layout.visible(&field));
        assert!(query(&format!("show {field}")).layout.visible(&field));
    }
    d.properties.insert("TQ_unknown".into(), json!(true));
    d.properties.insert("TQ_explain".into(), json!(true));
    d.properties.insert("TQ_short_mode".into(), json!(true));
    d.properties.insert("TQ_show_toolbar".into(), json!(false));
    d.properties.insert("TQ_extra_instructions".into(), json!("not done"));
    let q = parse("", &d).unwrap();
    assert!(q.layout.explain && q.layout.short && q.layout.count_at_top && !q.layout.visible("toolbar"));
    assert!(q.explain().contains("not done"));
    assert!(!parse("full mode", &d).unwrap().layout.short);
    assert!(query("short mode").layout.short);
    assert!(!query("hide backlink").layout.visible("nested backlink"));
}

#[test]
fn global_presets_placeholders_and_diagnostics() {
    let mut d = defaults();
    d.global = "done".into();
    d.properties.insert("team".into(), json!("blue"));
    d.presets.insert("choice".into(), "(not done) OR (done)".into());
    let tasks = [item(1, "blue true")];
    assert_eq!(parse("", &d).unwrap().run(&tasks, &Context::default()).total, 0);
    let q=parse("ignore global query\npreset this_file {{!here}}\npreset this_folder\npreset this_folder_only\n{{preset.this_root}}\npreset hide_everything\n{{preset.choice}}\nfilename includes {{query.file.filenameWithoutExtension}}\npath includes {{query.file.pathWithoutExtension}}\ndescription includes {{query.file.property('team')}} {{query.file.hasProperty('team')}}\nexplain\nstarts today\nfilename regex matches /home/i",&d).unwrap();
    assert!(!q.layout.visible("priority") && !q.layout.visible("backlink") && !q.layout.visible("created date"));
    assert_eq!(q.run(&tasks, &Context::default()).total, 1);
    assert!(q.explain().contains("2025-03-03"));
    assert!(q.explain().contains("blue true"));
    for bad in ["{{unknown}}", "{{query.file.nope}}", "{{query.file.root", "preset bogus", "preset folder"] {
        assert!(!diagnostics(&parse(bad, &d).unwrap_err()).is_empty());
    }
    d.presets.insert("loop".into(), "preset loop".into());
    assert!(parse("preset loop", &d).is_err());
}

#[test]
fn oversized_presets_and_nested_boolean_errors_are_diagnostic() {
    let mut d = defaults();
    d.presets.insert("big".into(), "x".repeat(1_000_001));
    for source in ["preset big", "{{preset.big}}"] {
        assert!(diagnostics(&parse(source, &d).unwrap_err()).contains("Excessive preset expansion"));
    }
    let deep = format!("{}done{}", "(".repeat(98), ")".repeat(98));
    for (source, message) in [(deep.as_str(), "Boolean expression too deep"), ("([done])", "Mixed delimiters")] {
        assert!(diagnostics(&parse(source, &d).unwrap_err()).contains(message));
    }
}

#[test]
fn sticky_regex_and_unfinished_continuation_anchor_at_start() {
    let tasks = [item(1, "abc"), item(2, "zabc")];
    assert_eq!(ids("\n description regex matches /ab/y\\", &tasks), [1]);
    assert!(ids(r"description includes abc\\", &tasks).is_empty());
}

#[test]
fn tree_skips_unmatched_intermediate_ancestors() {
    let mut tasks = [item(1, "keep"), item(2, "middle"), item(3, "keep")];
    tasks[1].parent = Some(1);
    tasks[2].parent = Some(2);
    assert_eq!(ids("show tree\ndescription includes keep", &tasks), [1, 2, 3]);
}

#[test]
fn empty_and_null_computed_groups_retain_their_rows() {
    let tasks = [item(1, "first"), item(2, "second")];
    let eval = |_: &str, t: &TaskItem| Some(if t.line == 1 { json!([]) } else { json!(null) });
    let ctx = Context { evaluate: Some(&eval), ..Context::default() };
    let result = query("group by function Value").run(&tasks, &ctx);
    assert_eq!(result.groups.len(), 2);
    assert!(result.groups.iter().all(|g| g.count == 1));
}

#[test]
fn tree_toolbar_and_copy_keep_descendants_in_source_order() {
    let mut tasks = [item(1, "Parent"), item(3, "Child"), item(2, "bullet"), item(4, "Other")];
    tasks[1].parent = Some(1);
    tasks[2].parent = Some(1);
    tasks[2].list_item = true;
    tasks[1].markdown = "    - [x] Child 📅 2025-03-03".into();
    let ctx = Context { search: "ARE", ..Context::default() };
    let r = query("show tree\ngroup by heading\nsort by description").run(&tasks, &ctx);
    assert_eq!(r.markdown(), "# Work\n- [ ] Parent\n    - bullet\n    - [x] Child 📅 2025-03-03");
    assert_eq!(ids("show tree", &tasks), [1, 2, 3, 4]);
}

#[test]
fn caller_expressions_filter_sort_and_make_multiple_groups() {
    let tasks = [item(1, "a"), item(2, "b"), item(3, "c")];
    let eval = |expr: &str, t: &TaskItem| match expr {
        "Include" => Some(json!(t.line < 3)),
        "Rank" => Some(json!(t.line)),
        "Buckets" => Some(json!(["x", "y"])),
        _ => None,
    };
    let ctx = Context { evaluate: Some(&eval), ..Context::default() };
    let r =
        query("filter by function Include\nsort by function reverse Rank\ngroup by function Buckets").run(&tasks, &ctx);
    assert_eq!(r.groups.len(), 2);
    assert_eq!(r.groups[0].count, 2);
    assert_eq!(r.groups[0].rows[0].item.line, 2);
}

#[test]
fn open_quick_search_obeys_global_filters_and_mode() {
    let mut tasks =
        [item(1, "a b c #yes"), item(2, "abc #yes"), item(3, "abc"), item(4, "abc #yes"), item(5, "cba #yes")];
    tasks[3].task.status = 'x';
    let q = query("tags include #yes");
    for (fuzzy, expected) in [(true, vec![2, 1]), (false, vec![2])] {
        assert_eq!(
            q.quick_search(&tasks, &Context::default(), "ABC", fuzzy).iter().map(|t| t.line).collect::<Vec<_>>(),
            expected
        );
    }
}
