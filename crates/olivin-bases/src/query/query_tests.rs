use std::cell::Cell;
use std::time::Instant;

use olivin_markdown::PropertyValue::{self, Checkbox, Date, List, Number, Text};
use olivin_vault::parse_date;

use crate::LinkRef;
use crate::expr::Duration;

use super::*;

#[derive(Default)]
struct Vault {
    records: Vec<FileRecord>,
    backlink_reads: Cell<usize>,
}

impl Files for Vault {
    fn all(&self) -> &[FileRecord] {
        &self.records
    }

    fn get(&self, path: &VaultPath) -> Option<&FileRecord> {
        self.all().iter().find(|file| &file.path == path)
    }

    fn resolve(&self, target: &str, _: &VaultPath) -> Option<VaultPath> {
        self.all()
            .iter()
            .find(|file| file.path.as_str() == target || file.path.stem() == target)
            .map(|file| file.path.clone())
    }

    fn backlinks(&self, _: &VaultPath) -> Vec<VaultPath> {
        self.backlink_reads.set(self.backlink_reads.get() + 1);
        Vec::new()
    }
}

fn now() -> Moment {
    Moment { date: parse_date("2026-01-05", "YYYY-MM-DD").unwrap(), hour: 12, minute: 0, second: 0 }
}

fn text(value: &str) -> PropertyValue {
    Text(value.into())
}

fn note(path: &str, tags: &[&str], properties: &[(&str, PropertyValue)]) -> FileRecord {
    FileRecord {
        path: VaultPath::new(path).unwrap(),
        size: 25,
        created: Some(now()),
        modified: Some(now()),
        tags: tags.iter().map(|tag| (*tag).into()).collect(),
        properties: properties.iter().map(|(key, value)| ((*key).into(), value.clone())).collect(),
        links: Vec::new(),
    }
}

fn vault(records: impl IntoIterator<Item = FileRecord>) -> Vault {
    Vault { records: records.into_iter().collect(), ..Vault::default() }
}

fn query(source: &str, files: &Vault) -> ViewResult {
    let base = BaseFile::parse(source).unwrap();
    run(&base, &base.views[0], &[], files, None, now(), "")
}

fn rows(group: &Group) -> Vec<&str> {
    group.rows.iter().map(|row| row.path.as_str()).collect()
}

fn label(group: &Group) -> String {
    group.key.display()
}

#[test]
fn observatory_example() {
    let observation = |path, tags: &[&str], station, frames, seconds| {
        let mut properties = vec![("frames", Number(frames)), ("seconds", Number(seconds))];
        if let Some(station) = station {
            properties.push(("station", text(station)));
        }
        note(path, tags, &properties)
    };
    let mut receiver = observation("Observations/Receiver.md", &[], Some("Basin"), 3.0, 5.0);
    receiver.links.push(LinkRef {
        target: "Calibration".into(),
        display: None,
        path: VaultPath::new("Calibration.md"),
        embed: false,
    });
    let files = vault([
        observation("Observations/Array.md", &["survey"], Some("Ridge"), 4.0, 6.0),
        receiver,
        observation("Observations/Roaming.md", &["survey"], None, 2.0, 6.0),
        observation("Observations/Coast.md", &["survey"], Some("Coast"), 2.0, 4.0),
        observation("Observations/Model.md", &["survey", "simulated"], None, 50.0, 6.0),
        observation("Observations/Draft.md", &["survey", "duplicate"], None, 50.0, 6.0),
        observation("Observations/Blink.md", &["survey"], None, 1.0, 6.0),
        observation("Observations/Unlisted.md", &[], None, 50.0, 6.0),
        observation("Storage/Array.md", &["survey"], None, 50.0, 6.0),
        note("Calibration.md", &[], &[]),
    ]);
    let result = query(include_str!("examples/observatory.base"), &files);
    assert!(result.problems.is_empty(), "{:?}", result.problems);
    assert_eq!(result.total, 4);
    assert_eq!(result.groups.iter().map(label).collect::<Vec<_>>(), ["Ridge", "", "Basin", "Coast"]);
    assert_eq!(rows(&result.groups[0]), ["Observations/Array.md"]);
    assert_eq!(rows(&result.groups[1]), ["Observations/Roaming.md"]);
    assert_eq!(rows(&result.groups[2]), ["Observations/Receiver.md"]);
    assert!(result.groups[3].rows.is_empty());
    assert_eq!(result.columns[1].name, "Observing station");
    assert_eq!(result.columns[3].name, "Shutter time");
    assert_eq!(result.groups[0].rows[0].cells[4].display(), "24 seconds captured");
    assert_eq!(result.summaries[2].as_ref().unwrap().value, Value::Number(9.0));
    assert_eq!(result.summaries[3].as_ref().unwrap().value, Value::Number(51.0));
}

#[test]
fn manual_group_order_keeps_hidden_keys_in_automatic_order() {
    let files = vault([note("A.md", &[], &[("state", text("a"))]), note("B.md", &[], &[("state", text("b"))])]);
    let result = query("views: [{groupBy: {property: state, direction: DESC}, groupOrder: [a, unused]}]", &files);
    assert_eq!(result.groups.iter().map(label).collect::<Vec<_>>(), ["a", "unused"]);
    assert_eq!(result.group_keys.iter().map(Value::display).collect::<Vec<_>>(), ["b", "a"]);
    assert!(query("views: [{}]", &files).group_keys.is_empty());
}

#[test]
fn kiln_example() {
    let firing = |path, kiln, hours, trays, released| {
        note(
            path,
            &["ceramics"],
            &[
                ("kiln", text(kiln)),
                ("started", text("2026-01-05")),
                ("fireHours", Number(hours)),
                ("shelves", Number(2.0)),
                ("traysPerShelf", Number(trays)),
                ("released", Checkbox(released)),
            ],
        )
    };
    let files = vault([
        firing("Anise.md", "Brick", 4.0, 4.0, false),
        firing("Saffron.md", "Brick", 4.0, 6.0, false),
        firing("Indigo.md", "Porcelain", 2.0, 1.0, false),
        firing("Juniper.md", "Brick", 3.0, 2.0, true),
        firing("Duplicate.pdf", "Brick", 2.0, 1.0, false),
    ]);
    let base = BaseFile::parse(include_str!("examples/kiln.base")).unwrap();
    let queue = run(&base, &base.views[0], &[], &files, None, now(), "");
    assert!(queue.problems.is_empty());
    assert_eq!(queue.groups.iter().map(label).collect::<Vec<_>>(), ["Brick", "Porcelain"]);
    assert_eq!(rows(&queue.groups[0]), ["Saffron.md", "Anise.md"]);
    assert_eq!(rows(&queue.groups[1]), ["Indigo.md"]);
    assert_eq!(queue.columns[2].name, "Loading plan");
    assert_eq!(queue.groups[0].rows[0].cells[2].display(), "Full load");
    assert_eq!(queue.groups[0].rows[0].cells[3].display(), "2026-01-05 04:00:00");
    assert_eq!(queue.groups[0].summaries[4].as_ref().unwrap().value, Value::Number(20.0));
    let dispatch = run(&base, &base.views[1], &[], &files, None, now(), "");
    assert_eq!(rows(&dispatch.groups[0]), ["Juniper.md"]);
}

#[test]
fn seed_bank_and_tide_survey_examples() {
    let seeds = vault([
        note(
            "Yarrow.md",
            &["seed"],
            &[("refrigerated", Checkbox(true)), ("packets", Number(3.0)), ("seedsPerPacket", Number(14.0))],
        ),
        note("Aspen.md", &[], &[("collector", text("Town nursery"))]),
        note("Alder.md", &["seed"], &[("retired", Checkbox(true)), ("refrigerated", Checkbox(true))]),
    ]);
    let base = BaseFile::parse(include_str!("examples/seed-bank.base")).unwrap();
    let drawers = run(&base, &base.views[0], &[], &seeds, None, now(), "");
    assert!(drawers.problems.is_empty());
    assert!(!drawers.grouped);
    assert_eq!(rows(&drawers.groups[0]), ["Aspen.md", "Yarrow.md"]);
    assert_eq!(drawers.groups[0].rows[0].cells[2].display(), "Dry cabinet");
    let cold_stock = run(&base, &base.views[1], &[], &seeds, None, now(), "");
    assert_eq!(rows(&cold_stock.groups[0]), ["Yarrow.md"]);
    assert_eq!(cold_stock.groups[0].rows[0].cells[2], Value::Number(42.0));

    let gauge =
        |path, height, reference| note(path, &[], &[("heightCm", Number(height)), ("referenceCm", Number(reference))]);
    let gauges = vault([
        gauge("Harbor logs/Pier-03.md", 250.0, 80.0),
        gauge("Harbor logs/Pier-07.md", 222.0, 98.0),
        gauge("Harbor logs/Pier-05.md", 193.0, 81.0),
        gauge("Harbor logs/Pier-Guide.md", 200.0, 100.0),
        gauge("Draft gauges/Pier-08.md", 220.0, 100.0),
    ]);
    let survey = query(include_str!("examples/tide-survey.base"), &gauges);
    assert!(survey.problems.is_empty());
    assert_eq!(survey.total, 3);
    assert_eq!(rows(&survey.groups[0]), ["Harbor logs/Pier-07.md", "Harbor logs/Pier-05.md"]);
    assert_eq!(survey.groups[0].rows[0].cells[1], Value::Number(7.0));
    assert_eq!(survey.summaries[2].as_ref().unwrap().value, Value::Number(1.24));
}

#[test]
fn filters_are_combined_and_not_excludes_any_match() {
    let files = vault([
        note("Keep.md", &["ok"], &[("enabled", Checkbox(true))]),
        note("NoTag.md", &[], &[("enabled", Checkbox(true))]),
        note("Disabled.md", &["ok"], &[("enabled", Checkbox(false))]),
        note("First.md", &["ok", "archived"], &[("enabled", Checkbox(true))]),
        note("Second.md", &["ok", "ignored"], &[("enabled", Checkbox(true))]),
    ]);
    let result = query(
        r#"
filters:
  and:
    - file.hasTag("ok")
    - not:
        - file.hasTag("archived")
        - file.hasTag("ignored")
views:
  - filters: enabled
"#,
        &files,
    );
    assert_eq!(rows(&result.groups[0]), ["Keep.md"]);
    let result = query("views: [{}]", &files);
    assert_eq!(rows(&result.groups[0]), ["Disabled.md", "First.md", "Keep.md", "NoTag.md", "Second.md"]);
    assert!(!result.grouped);
    assert_eq!(result.groups[0].key, Value::Null);
}

#[test]
fn bad_filter_passes_all_rows_and_reports_its_place_once() {
    let files = vault([note("One.md", &[], &[]), note("Two.md", &[], &[])]);
    let base = BaseFile::parse("filters: '('\nviews: [{}, {filters: {not: ['true', '(']}}]").unwrap();
    let result = run(&base, &base.views[1], &[], &files, None, now(), "");
    assert_eq!(result.total, 2);
    assert_eq!(
        result.problems.iter().map(|problem| problem.place.as_str()).collect::<Vec<_>>(),
        ["filters", "views[1].filters.not[1]"]
    );
    assert!(result.problems.iter().all(|problem| !problem.message.is_empty()));
}

#[test]
fn columns_search_sort_and_limit() {
    let row = |name, value, rank, cover| {
        note(name, &[], &[("field name", text(value)), ("rank", Number(rank)), ("cover", text(cover))])
    };
    let files = vault([
        row("B.md", "Match", 3.0, "hidden"),
        row("A.md", "Match", 3.0, ""),
        row("D.md", "Match", 5.0, ""),
        row("Z.md", "MATCH", 5.0, ""),
        row("C.md", "Unrelated", 6.0, "match"),
    ]);
    let base = BaseFile::parse(
        r#"
formulas:
  rank: 'rank * 2'
properties:
  note.field name:
    displayName: Field label
views:
  - order: [field name, file.name, formula.rank]
    limit: 3
    sort:
      - property: formula.rank
        direction: DESC
      - property: note.field name
        direction: ASC
"#,
    )
    .unwrap();
    let extra = ["cover".into(), "note.field name".into(), "file.name".into(), "cover".into()];
    let result = run(&base, &base.views[0], &extra, &files, None, now(), "mAtCh");
    assert_eq!(result.total, 4);
    assert_eq!(rows(&result.groups[0]), ["Z.md", "D.md", "A.md"]);
    assert_eq!(
        result.columns.iter().map(|column| (column.name.as_str(), column.shown)).collect::<Vec<_>>(),
        [("Field label", true), ("file.name", true), ("formula.rank", true), ("cover", false)]
    );
    assert_eq!(
        result.groups[0].rows[0].cells,
        [Value::Text("MATCH".into()), Value::Text("Z.md".into()), Value::Number(10.0), Value::Text(String::new())]
    );
    let result = run(&base, &base.views[0], &extra, &files, None, now(), "hidden");
    assert_eq!(result.total, 0);
}

#[test]
fn grouping_preserves_sorted_rows_and_manages_visibility() {
    let files = vault([
        note("D.md", &[], &[("status", text("Done"))]),
        note("N.md", &[], &[]),
        note("A.md", &[], &[("status", text("Active"))]),
        note("B.md", &[], &[("status", text("Done"))]),
    ]);
    let base = BaseFile::parse(
        r#"
views:
  - groupBy: {property: status, direction: DESC}
    order: [file.name]
    summaries: {file.name: Filled}
"#,
    )
    .unwrap();
    let mut view = base.views[0].clone();
    let result = run(&base, &view, &[], &files, None, now(), "");
    assert!(result.grouped);
    assert_eq!(result.groups.iter().map(label).collect::<Vec<_>>(), ["", "Done", "Active"]);
    assert_eq!(result.groups[0].key, Value::Null);
    assert_eq!(rows(&result.groups[1]), ["B.md", "D.md"]);
    view.group_order = Some(vec![Some("Done".into()), None, Some("Planned".into())]);
    let result = run(&base, &view, &[], &files, None, now(), "");
    assert_eq!(result.groups.iter().map(label).collect::<Vec<_>>(), ["Done", "", "Planned"]);
    assert!(result.groups[2].rows.is_empty());
    assert_eq!(result.summaries[0].as_ref().unwrap().value, Value::Number(3.0));
    view.limit = Some(2);
    let result = run(&base, &view, &[], &files, None, now(), "");
    assert_eq!(result.total, 4);
    assert_eq!(rows(&result.groups[0]), ["B.md"]);
    assert_eq!(result.summaries[0].as_ref().unwrap().value, Value::Number(1.0));
    view.group_order = Some(vec![]);
    let result = run(&base, &view, &[], &files, None, now(), "");
    assert!(result.groups.is_empty());
}

#[test]
fn list_groups_are_not_split_into_their_items() {
    let files = vault([
        note("Z.md", &[], &[("items", List(vec!["first".into(), "second".into()]))]),
        note("B.md", &[], &[("items", List(vec!["first".into()]))]),
        note("A.md", &[], &[("items", List(vec!["first".into(), "second".into()]))]),
    ]);
    let result = query("views: [{groupBy: {property: items, direction: ASC}}]", &files);
    assert_eq!(result.groups.iter().map(label).collect::<Vec<_>>(), ["first", "first, second"]);
    assert_eq!(rows(&result.groups[1]), ["A.md", "Z.md"]);
}

#[test]
fn built_in_summaries_apply_to_columns_and_each_group() {
    let row = |name, group, n, day: &str, checked| {
        note(
            name,
            &[],
            &[("group", text(group)), ("amount", Number(n)), ("when", Date(day.into())), ("done", Checkbox(checked))],
        )
    };
    let files = vault([
        row("A.md", "a", 2.0, "2026-01-01", true),
        row("B.md", "a", 6.0, "2026-01-03", false),
        note("C.md", &[], &[("group", text("a"))]),
        row("D.md", "b", 10.0, "2026-01-05", true),
    ]);
    for (name, property, overall, a, b) in [
        ("Average", "amount", "6", "4", "10"),
        ("Min", "amount", "2", "2", "10"),
        ("Max", "amount", "10", "6", "10"),
        ("Sum", "amount", "18", "8", "10"),
        ("Range", "amount", "8", "4", "0"),
        ("Median", "amount", "6", "4", "10"),
        ("Stddev", "amount", "3.265986323710904", "2", "0"),
        ("Earliest", "when", "2026-01-01", "2026-01-01", "2026-01-05"),
        ("Latest", "when", "2026-01-05", "2026-01-03", "2026-01-05"),
        ("Range", "when", "345600s", "172800s", "0s"),
        ("Checked", "done", "2", "1", "1"),
        ("Unchecked", "done", "1", "1", "0"),
        ("Empty", "done", "1", "1", "0"),
        ("Filled", "done", "3", "2", "1"),
        ("Unique", "done", "3", "3", "1"),
    ] {
        let result = query(
            &format!(
                "views: [{{groupBy: {{property: group, direction: ASC}}, order: [file.name, {property}], summaries: {{{property}: {name}}}}}]"
            ),
            &files,
        );
        assert!(result.problems.is_empty());
        assert!(result.summaries[0].is_none());
        let overall_summary = result.summaries[1].as_ref().unwrap();
        assert_eq!(overall_summary.name, name);
        assert_eq!(overall_summary.value.display(), overall, "{name} of {property}");
        assert_eq!(result.groups[0].summaries[1].as_ref().unwrap().value.display(), a, "{name} of {property}");
        assert_eq!(result.groups[1].summaries[1].as_ref().unwrap().value.display(), b, "{name} of {property}");
        if name == "Range" && property == "when" {
            assert_eq!(overall_summary.value, Value::Duration(Duration { months: 0.0, milliseconds: 345_600_000.0 }));
        }
    }
}

fn summary(files: &Vault, name: &str) -> Value {
    let source = format!("views: [{{order: [item], summaries: {{item: {name}}}}}]");
    let result = query(&source, files);
    assert!(result.problems.is_empty());
    result.summaries[0].as_ref().unwrap().value.clone()
}

#[test]
fn empty_views_have_zero_totals_but_no_extrema_or_statistics() {
    let files = Vault::default();
    for name in ["Sum", "Empty", "Filled", "Checked", "Unchecked", "Unique"] {
        assert_eq!(summary(&files, name), Value::Number(0.0), "{name}");
    }
    for name in ["Average", "Min", "Max", "Range", "Median", "Stddev", "Earliest", "Latest"] {
        assert_eq!(summary(&files, name), Value::Null, "{name}");
    }
}

#[test]
fn mixed_columns_count_false_zero_and_empty_text_as_filled_without_coercion() {
    let files = vault([
        note("A.md", &[], &[("item", Number(0.0))]),
        note("B.md", &[], &[("item", Number(-4.0))]),
        note("C.md", &[], &[("item", Checkbox(false))]),
        note("D.md", &[], &[("item", text(""))]),
        note("E.md", &[], &[("item", text("12"))]),
        note("F.md", &[], &[]),
    ]);
    for (name, expected) in [("Filled", 5.0), ("Average", -2.0), ("Range", 4.0), ("Unchecked", 1.0), ("Unique", 6.0)] {
        assert_eq!(summary(&files, name), Value::Number(expected), "{name}");
    }
}

#[test]
fn date_ranges_keep_subsecond_precision_across_day_boundaries() {
    let row = |name, time: &str| note(name, &[], &[("item", PropertyValue::DateTime(time.into()))]);
    let files = vault([row("A.md", "2026-01-02T00:00:00.001"), row("B.md", "2026-01-01T23:59:59.999")]);
    assert_eq!(summary(&files, "Range"), Value::Duration(Duration { months: 0.0, milliseconds: 2.0 }));
}

#[test]
fn custom_summaries_see_visible_values_in_group_and_row_order() {
    let files = vault([
        note("A.md", &[], &[("team", text("blue"))]),
        note("B.md", &[], &[("team", text("red"))]),
        note("C.md", &[], &[("team", text("blue"))]),
        note("D.md", &[], &[]),
    ]);
    let result = query(
        r#"
summaries:
  Names: 'values.join(",")'
views:
  - order: [file.name]
    groupBy: {property: team, direction: ASC}
    groupOrder: [red, blue]
    sort: [{property: file.name, direction: DESC}]
    summaries: {file.name: Names}
"#,
        &files,
    );
    assert_eq!(result.summaries[0].as_ref().unwrap().value.display(), "B.md,C.md,A.md");
    assert_eq!(result.groups[1].summaries[0].as_ref().unwrap().value.display(), "C.md,A.md");
}

#[test]
fn custom_and_unknown_summaries_and_bad_summary_syntax() {
    let files = vault([note("A.md", &[], &[("amount", Number(3.0))]), note("B.md", &[], &[("amount", Number(8.0))])]);
    let result = query(
        r#"
summaries:
  Custom: 'values.mean().round(0)'
  Broken: 'values.('
views:
  - order: [note.amount, file.name, file.ext]
    summaries: {amount: Custom, file.name: Missing, file.ext: Broken}
"#,
        &files,
    );
    assert_eq!(result.summaries[0].as_ref().unwrap().value, Value::Number(6.0));
    assert_eq!(result.groups[0].summaries[0].as_ref().unwrap().value, Value::Number(6.0));
    assert!(result.summaries[1..].iter().all(|summary| matches!(summary.as_ref().unwrap().value, Value::Error(_))));
    assert_eq!(
        result.problems.iter().map(|problem| problem.place.as_str()).collect::<Vec<_>>(),
        ["summaries.Broken", "views[0].summaries.file.name"]
    );
}

#[test]
fn bad_formulas_and_cycles_are_error_cells() {
    let files = vault([note("A.md", &[], &[]), note("B.md", &[], &[])]);
    let result = query(
        r#"
formulas:
  bad: '1 +'
  dependent: 'formula.bad'
  a: 'formula.b'
  b: 'formula.a'
views: [{order: [formula.bad, formula.dependent, formula.a, formula.b]}]
"#,
        &files,
    );
    assert_eq!(result.problems.len(), 1);
    assert_eq!(result.problems[0].place, "formulas.bad");
    for row in &result.groups[0].rows {
        assert!(matches!(&row.cells[0], Value::Error(message) if message == &result.problems[0].message));
        assert_eq!(row.cells[0], row.cells[1]);
        assert!(
            row.cells[2..].iter().all(|cell| matches!(cell, Value::Error(message) if message.contains("circular")))
        );
    }
}

#[test]
fn formulas_are_evaluated_once_per_row_across_the_query() {
    let files = vault([note("A.md", &[], &[]), note("B.md", &[], &[])]);
    let result = query(
        r#"
filters: 'formula.dependent == 1'
formulas:
  read: 'file.backlinks.length'
  dependent: 'formula["read"] + 1'
views:
  - order: [formula.read, formula.dependent]
    filters: 'formula.read == 0'
    sort: [{property: formula.read, direction: ASC}]
    groupBy: {property: formula.dependent, direction: ASC}
    summaries: {formula.read: Sum}
"#,
        &files,
    );
    assert_eq!(result.total, 2);
    assert_eq!(files.backlink_reads.get(), 2);
    assert_eq!(result.groups[0].rows[0].cells, [Value::Number(0.0), Value::Number(1.0)]);
}

#[test]
fn row_and_this_use_the_caller_clock() {
    let files = vault([note("A.md", &[], &[]), note("B.md", &[], &[])]);
    let base = BaseFile::parse(
        r#"
filters: 'this.file.name != file.name && now().hour == 12'
views: [{order: [file.name]}]
"#,
    )
    .unwrap();
    let result = run(&base, &base.views[0], &[], &files, files.all().first(), now(), "");
    assert_eq!(rows(&result.groups[0]), ["B.md"]);
}

#[test]
fn cost_of_ten_thousand_rows() {
    let files = vault((0..10_000).rev().map(|i| {
        note(
            &format!("Row {i:04}.md"),
            &["task"],
            &[("rank", Number(f64::from(i))), ("status", text(if i % 2 == 0 { "Active" } else { "Done" }))],
        )
    }));
    let base = BaseFile::parse(
        r#"
filters:
  and:
    - file.hasTag("task")
    - 'file.ext == "md"'
formulas:
  rank: 'rank * 2'
  label: 'formula.rank.toString() + ": " + status'
views:
  - filters: 'formula.rank >= 0'
    order: [file.name, formula.rank, formula.label]
    sort: [{property: formula.rank, direction: DESC}]
    groupBy: {property: status, direction: ASC}
"#,
    )
    .unwrap();
    let start = Instant::now();
    let result = run(&base, &base.views[0], &[], &files, None, now(), "");
    eprintln!("10,000 files, three filters, two formulas, one sort and one group: {:?}", start.elapsed());
    assert!(result.problems.is_empty());
    assert_eq!(result.total, 10_000);
    assert_eq!(result.groups[0].rows.len(), 5_000);
    assert_eq!(result.groups[1].rows[0].path.as_str(), "Row 9999.md");
}
