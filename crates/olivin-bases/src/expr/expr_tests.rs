use std::collections::BTreeMap;

use olivin_core::VaultPath;
use olivin_markdown::PropertyValue::{Checkbox, Date, DateTime, List, Number, Other, Text};
use olivin_vault::Moment;

use crate::{FileRecord, Files, LinkRef};

use super::{DateValue, Scope, Value, parse};

pub(super) fn path(text: &str) -> VaultPath {
    VaultPath::new(text).unwrap()
}

pub(super) fn moment(text: &str) -> Moment {
    DateValue::parse(text).unwrap().moment
}

pub(super) struct Fixture(Vec<FileRecord>);

impl Fixture {
    pub(super) fn new() -> Self {
        let note = |name, properties| FileRecord {
            path: path(name),
            size: 23,
            created: Some(moment("2025-01-03 12:00:00")),
            modified: Some(moment("2025-01-05 12:00:00")),
            properties,
            tags: vec!["tag2/sub".into(), "urgent".into()],
            links: vec![],
        };
        let link =
            |target: &str, file, embed| LinkRef { target: target.into(), path: Some(path(file)), display: None, embed };
        let mut row = note(
            "notes/sub/Row.md",
            vec![
                ("price".into(), Number(12.5)),
                ("quantity".into(), Number(2.0)),
                ("age".into(), Number(5.0)),
                ("tax".into(), Number(1.5)),
                ("discount".into(), Number(0.5)),
                ("part".into(), Number(1.0)),
                ("whole".into(), Number(4.0)),
                ("tags".into(), List(vec!["urgent".into()])),
                ("impact".into(), Number(9.0)),
                ("effort".into(), Number(2.0)),
                ("urgency".into(), Number(4.0)),
                ("monthlyUses".into(), Number(6.0)),
                ("first_name".into(), Text("Ada".into())),
                ("last_name".into(), Text("Lovelace".into())),
                ("status".into(), Text("Working".into())),
                ("description".into(), Text("A note".into())),
                ("isModified".into(), Checkbox(true)),
                ("important".into(), Checkbox(true)),
                ("start_date".into(), Date("2024-12-01".into())),
                ("due_date".into(), DateTime("2024-12-15T00:01".into())),
                ("release_date".into(), Date("2025-01-10".into())),
                ("spaced name".into(), Text("Looked up".into())),
                ("project".into(), Text("[[Project#Description|My project]]".into())),
                ("tasks".into(), List(vec!["[[Task A]]".into(), "[[Task B]]".into()])),
                ("author".into(), Text("[[Project]]".into())),
                ("authors".into(), List(vec!["[[Project]]".into()])),
                ("image-property".into(), Text("https://obsidian.md/logo.svg".into())),
                ("external".into(), Text("https://obsidian.md".into())),
                ("not_a_link".into(), Text("See [[Project]]".into())),
                ("also_not_a_link".into(), Text("[[Project]][[Task A]]".into())),
                ("bad_url".into(), Text("https://obsidian.md a".into())),
                ("data".into(), Other(" {key: [2, true], other: {name: Bob}}".into())),
            ],
        );
        row.links = vec![link("Project", "notes/Project.md", false), link("logo.png", "logo.png", true)];
        let mut task_a =
            note("notes/Task A.md", vec![("hours".into(), Number(2.0)), ("status".into(), Text("Done".into()))]);
        task_a.links = vec![link("Row", "notes/sub/Row.md", false)];
        let mut task_b =
            note("notes/Task B.md", vec![("hours".into(), Number(3.0)), ("status".into(), Text("Working".into()))]);
        task_b.links = vec![link("Row", "notes/sub/Row.md", false)];
        Self(vec![
            row,
            note("notes/Project.md", vec![("status".into(), Text("Active".into()))]),
            task_a,
            task_b,
            note("logo.png", vec![]),
        ])
    }

    pub(super) fn scope(&self) -> Scope<'_> {
        let mut scope = Scope::new(self, moment("2025-01-08 12:00:00"));
        scope.row = self.0.first();
        scope.this = self.0.get(1);
        scope
    }
}

impl Files for Fixture {
    fn all(&self) -> &[FileRecord] {
        &self.0
    }
    fn get(&self, path: &VaultPath) -> Option<&FileRecord> {
        self.0.iter().find(|file| &file.path == path)
    }
    fn resolve(&self, target: &str, _from: &VaultPath) -> Option<VaultPath> {
        self.0
            .iter()
            .find(|file| file.path.as_str() == target || file.path.stem() == target || file.path.file_name() == target)
            .map(|file| file.path.clone())
    }
    fn backlinks(&self, path: &VaultPath) -> Vec<VaultPath> {
        self.0
            .iter()
            .filter(|file| file.links.iter().any(|link| link.path.as_ref() == Some(path)))
            .map(|file| file.path.clone())
            .collect()
    }
}

pub(super) fn eval(scope: &Scope<'_>, source: &str) -> Value {
    parse(source).unwrap_or_else(|error| panic!("{source}: {error}")).eval(scope)
}

pub(super) fn eq(scope: &Scope<'_>, source: &str, expected: Value) {
    assert_eq!(eval(scope, source), expected, "{source}");
}

pub(super) fn examples(scope: &Scope<'_>, cases: &[(&str, &str)]) {
    for (expr, expected) in cases {
        let expected = eval(scope, expected);
        assert!(!matches!(expected, Value::Error(_)), "invalid expected value: {expected:?}");
        eq(scope, expr, expected);
    }
}

pub(super) fn errors(scope: &Scope<'_>, sources: &[&str]) {
    for source in sources {
        assert!(matches!(eval(scope, source), Value::Error(message) if !message.is_empty()), "{source}");
    }
}

#[test]
fn equal_precedence_is_left_associative_and_postfix_binds_before_signs() {
    let vault = Fixture::new();
    examples(
        &vault.scope(),
        &[
            ("20 - 6 - 3 + 1", "12"),
            ("24 / 4 / 2 * 5 % 4", "3"),
            ("-2.7.floor() + +[3,4][1]", "2"),
            ("true || false && false", "true"),
            ("false == 2 + 3 * 4 <= 13", "true"),
            ("!false != 4 > 3 && false || 3 >= 4", "false"),
        ],
    );
}

#[test]
fn unicode_literals_and_escaped_controls_survive_multiline_input() {
    let vault = Fixture::new();
    let scope = vault.scope();
    eq(
        &scope,
        "{東京2: [\r\n .5E+2, null, true, false,],}.東京2",
        Value::list([Value::Number(50.0), Value::Null, Value::Bool(true), Value::Bool(false)]),
    );
    eq(&scope, r#""\"\\\r\n\t\b\f\x41\u00fc😀""#, Value::Text("\"\\\r\n\t\u{8}\u{c}Aü😀".into()));
    eq(&scope, r"'it\'s'", Value::Text("it's".into()));
}

#[test]
fn syntax_errors_highlight_bad_tokens_or_the_missing_delimiter_at_eof() {
    for (source, range) in [
        ("", 0..0),
        (" \r\n", 3..3),
        ("(2 + 1", 6..6),
        ("[1, 2)", 5..6),
        ("file.42", 5..6),
        ("{名 2}", 5..6),
        ("'😀' true", 7..8),
        ("1 + 1e999", 4..9),
        (r"'\xg'", 3..4),
        (r"'\uD800'", 3..7),
        ("  'ü", 2..5),
        ("'abc\\", 0..5),
        ("/x/z", 0..4),
        ("/(/", 0..3),
        ("1 + /a\\", 4..7),
    ] {
        let error = parse(source).unwrap_err();
        assert_eq!(error.range, range, "{source}");
        assert!(!error.message.is_empty(), "{source}");
    }
}

#[test]
fn displayed_regex_is_a_reusable_literal_with_canonical_flags() {
    let vault = Fixture::new();
    let scope = vault.scope();
    let regex = eval(&scope, r"/notes\/東京/ig");
    assert_eq!(regex.display(), r"/notes\/東京/gi");
    eq(&scope, &regex.display(), regex);
}

#[test]
fn equality_never_coerces_unlike_values_with_matching_display_text() {
    let vault = Fixture::new();
    let scope = vault.scope();
    let values = [
        "false",
        "0",
        "''",
        "today()",
        "duration('0s')",
        "file",
        "external",
        "[]",
        "{}",
        "//",
        "html('')",
        "image('')",
        "icon('')",
        "null",
    ];
    for (i, left) in values.iter().enumerate() {
        for (j, right) in values.iter().enumerate() {
            eq(&scope, &format!("{left} == {right}"), Value::Bool(i == j));
            eq(&scope, &format!("{left} != {right}"), Value::Bool(i != j));
        }
    }
    errors(&scope, &["0 < false", "today() >= 0", "null <= 1", "1 > '0'", "true + 1", "-'1'", "3 % 0", "1e308 * 2"]);
}

#[test]
fn a_property_beyond_the_old_size_limit_reads_like_any_other() {
    let mut vault = Fixture::new();
    let huge = "a".repeat(1_200_000);
    vault.0[0].properties.push(("huge".into(), Text(huge.clone())));
    let scope = vault.scope();
    let invalid = BTreeMap::new();
    let mut row = super::eval::Eval::for_row(&scope, &invalid);
    assert_eq!(row.property(("note", "huge")), Value::Text(huge));
    assert_eq!(row.property(("note", "price")), Value::Number(12.5));
}

#[test]
fn one_flat_chain_beyond_the_old_limits_parses_evaluates_and_frees_without_recursing() {
    // 600 000 terms are more than a million steps of work, and one left spine:
    // parsing, evaluating and freeing it must all stay flat.
    let source = format!("1{}", " + 1".repeat(600_000));
    let vault = Fixture::new();
    let expr = parse(&source).unwrap();
    assert_eq!(expr.eval(&vault.scope()), Value::Number(600_001.0));
}

#[test]
fn chains_longer_than_the_old_depth_limit_work_inside_a_formula() {
    let vault = Fixture::new();
    let mut scope = vault.scope();
    let body = format!("1{}", " + 1".repeat(199));
    let formulas = BTreeMap::from([("total".into(), parse(&body).unwrap())]);
    scope.formulas = Some(&formulas);
    eq(&scope, "formula.total + 1", Value::Number(201.0));
}

#[test]
fn text_and_lists_beyond_the_old_size_limits_hold() {
    let vault = Fixture::new();
    let scope = vault.scope();
    eq(&scope, "'ab'.repeat(600000).length", Value::Number(1_200_000.0));
    eq(&scope, "'a'.repeat(150000).split('').length", Value::Number(150_000.0));
    eq(&scope, "'a'.repeat(120000).split('').map(value.length).length", Value::Number(120_000.0));
}

#[test]
fn nesting_beyond_the_old_limit_is_read() {
    let vault = Fixture::new();
    let scope = vault.scope();
    let deeply = format!("{}1{}", "(".repeat(5_000), ")".repeat(5_000));
    eq(&scope, &deeply, Value::Number(1.0));
    // Function arguments nested well past the old 64 levels.
    let calls = format!("{}1{}", "number(".repeat(400), ")".repeat(400));
    eq(&scope, &calls, Value::Number(1.0));
    // A list nested the same way keeps its shape and is not cut short.
    let lists = format!("{}1{}", "[".repeat(1_000), "]".repeat(1_000));
    let value = parse(&lists).unwrap().eval(&scope);
    assert!(!matches!(value, Value::Error(_)), "nested lists stay a value: {value:?}");
    let mut depth = 0;
    let mut current = &value;
    while let Value::List(items) = current {
        let Some(item) = items.first() else { break };
        depth += 1;
        current = item;
    }
    assert_eq!(depth, 1_000);
}

#[test]
fn dynamic_keys_distinguish_missing_properties_from_invalid_access() {
    let vault = Fixture::new();
    let mut scope = vault.scope();
    let formulas = BTreeMap::from([("total.cost".into(), parse("quantity * price").unwrap())]);
    scope.formulas = Some(&formulas);
    examples(
        &scope,
        &[
            ("formula['total.' + 'cost']", "25"),
            ("note['pri' + 'ce']", "12.5"),
            ("file['note']['first_name']", "'Ada'"),
            ("{}.absent", "null"),
            ("'Ü😀東'[1]", "'😀'"),
            ("external[5]", "':'"),
        ],
    );
    errors(
        &scope,
        &["formula.missing", "note[0]", "formula[null]", "{}[1]", "'Ü😀東'[3]", "external[-1]", "[][1e100]"],
    );
    scope.row = None;
    examples(
        &scope,
        &[("file", "null"), ("note.price", "null"), ("this.status", "'Active'"), ("link('#Here').asFile()", "this")],
    );
    scope.this = None;
    eq(&scope, "this", Value::Null);
    errors(&scope, &["file.name", "this.status"]);
}

#[test]
fn nested_front_matter_preserves_types_and_resolves_links_from_its_own_note() {
    let mut vault = Fixture::new();
    vault.0[1].properties.extend([
        ("nested".into(), Other("[null, 1.25, {here: '[[#Local]]', site: 'HTTP://example.org'}]".into())),
        ("raw".into(), Other("[&a original, *a]".into())),
        ("bad".into(), Date("2025-02-29".into())),
    ]);
    let scope = vault.scope();
    examples(
        &scope,
        &[
            ("this.nested[0]", "null"),
            ("this.nested[1]", "1.25"),
            ("this.nested[2].here.asFile() == this", "true"),
            ("this.nested[2].site.isType('url')", "true"),
            ("this.raw", "'[&a original, *a]'"),
        ],
    );
    errors(&scope, &["this.bad"]);
}

#[test]
fn file_metadata_keeps_missing_times_and_unresolved_embed_aliases() {
    let mut vault = Fixture::new();
    let row = &mut vault.0[0];
    row.path = path("Übung 1.v2.md");
    row.created = None;
    row.modified = None;
    row.links = vec![LinkRef { target: "lost.png".into(), display: Some("図".into()), path: None, embed: true }];
    examples(
        &vault.scope(),
        &[
            ("[file.folder, file.basename, file.ext]", "['', 'Übung 1.v2', 'md']"),
            ("[file.ctime, file.mtime]", "[null, null]"),
            ("file.embeds[0].toString()", "'図'"),
            ("file.links[0].asFile()", "null"),
            ("file.hasLink('lost.png')", "false"),
        ],
    );
}

#[test]
fn calendar_arithmetic_preserves_milliseconds_across_midnight_and_the_epoch() {
    let vault = Fixture::new();
    let scope = vault.scope();
    for (source, expected) in [
        ("date('1970-01-01') - '0.001s'", "1969-12-31 23:59:59.999"),
        ("date('2024-03-31T12:30:00.01') - duration('1M')", "2024-02-29 12:30:00.010"),
        ("date('2024-12-31 23:59:59.999') + '0.001s'", "2025-01-01 00:00:00"),
        ("today() - '1M'", "2024-12-08"),
    ] {
        assert_eq!(eval(&scope, source).display(), expected, "{source}");
    }
    examples(
        &scope,
        &[
            ("number(date('1969-12-31 23:59:59.999'))", "-1"),
            ("(today() - now()).minutes", "-720"),
            ("(-duration('1m') / 2).seconds", "-30"),
            ("(duration('1s') - duration('0.25s')).milliseconds", "750"),
        ],
    );
}

#[test]
fn calendar_arithmetic_rejects_days_beyond_the_last_year() {
    let last = DateValue::midnight(olivin_vault::Date { year: i32::MAX, month: 12, day: 31 });
    assert!(last.add(super::Duration::parse("1d").unwrap()).is_none());
}

#[test]
fn malformed_clocks_and_invalid_duration_operations_are_cell_errors() {
    let vault = Fixture::new();
    let scope = vault.scope();
    for clock in ["1:00", "24:00", "23:60", "23:59:60", "00:00:00.", "00:00:00.0001", "00:00:00:00"] {
        errors(&scope, &[&format!("date('2025-01-01T{clock}')")]);
    }
    errors(
        &scope,
        &[
            "date('')",
            "today().weekday",
            "duration('1d').years",
            "now() + '1D'",
            "duration('1h') / 0",
            "duration('1e308y')",
        ],
    );
}

#[test]
fn relative_time_uses_the_scope_clock_for_short_and_calendar_intervals() {
    let vault = Fixture::new();
    for (shift, expected) in [
        ("44s", "in a few seconds"),
        ("-45s", "a minute ago"),
        ("90s", "in 2 minutes"),
        ("-3h", "3 hours ago"),
        ("1d", "in a day"),
        ("-1M", "a month ago"),
        ("2M", "in 2 months"),
        ("-1y", "a year ago"),
        ("2y", "in 2 years"),
    ] {
        eq(&vault.scope(), &format!("(now() + '{shift}').relative()"), Value::Text(expected.into()));
    }
}

#[test]
fn operators_and_properties() {
    let vault = Fixture::new();
    let scope = vault.scope();
    examples(
        &scope,
        &[
            ("2 + 3 * 4 == 14 && !false || false", "true"),
            ("(2 + 3) * 4 - 20", "0"),
            ("12 / 3 % 3 + -.5 + 2.5e-1", "0.75"),
            ("true || nope()", "true"),
            ("false && nope()", "false"),
            ("true && 8", "true"),
            ("1 < 2 && 2 <= 2 && 3 >= 2 && 4 > 2", "true"),
            ("null == 0", "false"),
            (r#"'foo' + 23"#, "'foo23'"),
            (r#"23 + 'foo'"#, "'23foo'"),
            (r#"'a\n\x43\u00e9'.length"#, "4"),
            ("price * quantity", "25"),
            ("note.price == price", "true"),
            (r#"note["spaced name"]"#, "'Looked up'"),
            (r#"note[""]"#, "null"),
            ("missing", "null"),
            ("note.missing", "null"),
            ("file.name", "'Row.md'"),
            ("file.basename", "'Row'"),
            ("file.folder", "'notes/sub'"),
            ("file.path", "'notes/sub/Row.md'"),
            ("file.ext == 'md'", "true"),
            ("file.file == file", "true"),
            ("file.size", "23"),
            ("file.tags", "['tag2/sub', 'urgent']"),
            ("file.ctime", "date('2025-01-03 12:00:00')"),
            ("file.mtime", "date('2025-01-05 12:00:00')"),
            ("file.properties.status", "'Working'"),
            ("file.embeds", "[link('logo.png')]"),
            ("file.links", "[link('Project'),link('logo.png')]"),
            ("file.backlinks", "[link('Task A'), link('Task B')]"),
            ("this.file.name", "'Project.md'"),
            ("this.note.status", "'Active'"),
            ("this.file.folder", "'notes'"),
            ("file.hasLink(this.file)", "true"),
            ("author == this", "true"),
            ("authors.contains(this)", "true"),
            ("project != file", "true"),
            ("project", "link('notes/Project.md')"),
            ("project.toString()", "'My project'"),
            ("external.isType('url')", "true"),
            ("not_a_link.isType('string') && also_not_a_link.isType('string') && bad_url.isType('string')", "true"),
            ("data.key[0] == 2 && data.key[1] == true && data.other['name'] == 'Bob'", "true"),
            ("{'name': 'value'}['name']", "'value'"),
            ("{a: 1, b: 2} == {b: 2, a: 1}", "true"),
            ("'a😀é'.slice(-2)", "'😀é'"),
            ("'a😀é'.length", "3"),
            ("link('Missing#one') == link('Missing#two')", "false"),
            ("link('Missing') == link('Missing', 'alias')", "true"),
        ],
    );
}

#[test]
fn calendar_units_scope_clock_and_dates() {
    let vault = Fixture::new();
    let scope = vault.scope();
    for (versions, expected) in [
        (["y", " year", " years"], "2025-12-01"),
        (["M", " month", " months"], "2025-01-01"),
        (["w", " week", " weeks"], "2024-12-08"),
        (["d", " day", " days"], "2024-12-02"),
        (["h", " hour", " hours"], "2024-12-01 01:00:00"),
        (["m", " minute", " minutes"], "2024-12-01 00:01:00"),
        (["s", " second", " seconds"], "2024-12-01 00:00:01"),
    ] {
        for suffix in versions {
            let expr = format!("date('2024-12-01') + '1{suffix}'");
            assert_eq!(eval(&scope, &expr).display(), expected, "{expr}");
        }
    }
    assert_eq!(eval(&scope, r#"date("2024-12-01") + "1M" + "4h" + "3m""#).display(), "2025-01-01 04:03:00");
    assert_eq!(eval(&scope, "today()").display(), "2025-01-08");
    examples(
        &scope,
        &[
            ("now()", "date('2025-01-08 12:00:00')"),
            ("today()", "date('2025-01-08 00:00:00')"),
            ("now() + '1 day'", "date('2025-01-09 12:00:00')"),
            ("file.mtime > now() - '1 week'", "true"),
            ("(note.release_date - today()).days", "2"),
            ("note.due_date < now() && note.due_date >= start_date", "true"),
            ("date('2024-01-31') + '1M'", "date('2024-02-29')"),
            ("date('2024-02-29') + '1y'", "date('2025-02-28')"),
            ("date('2025-01-01') - '1s'", "date('2024-12-31 23:59:59')"),
            ("today() + '-1.5 hours'", "date('2025-01-07 22:30:00')"),
            ("(duration('1M')).days", "30"),
            ("(duration('1.5M') + duration('1d')).days", "46"),
            ("(date('2024-12-01') + '1.5M').format('YYYY-MM-DD')", "'2025-01-16'"),
        ],
    );
}

#[test]
fn documented_formulas_and_linked_note_rollups() {
    let vault = Fixture::new();
    let mut scope = vault.scope();
    let formulas = BTreeMap::from([
        ("price_per_unit".into(), parse("price / quantity").unwrap()),
        ("markup".into(), parse("formula.price_per_unit * 1.1").unwrap()),
        ("Owned".into(), parse("2.8").unwrap()),
        ("cycle_a".into(), parse("formula.cycle_b").unwrap()),
        ("cycle_b".into(), parse("formula.cycle_a").unwrap()),
    ]);
    scope.formulas = Some(&formulas);
    examples(
        &scope,
        &[
            ("formula.markup", "6.875000000000001"),
            ("price * quantity", "25"),
            (r#"file.name + " - " + description"#, "'Row.md - A note'"),
            ("price + tax", "14"),
            ("price - discount", "12"),
            ("price / quantity", "6.25"),
            ("(part / whole) * 100", "25"),
            ("price > 100", "false"),
            ("age < 18", "true"),
            (r#"status == "Done""#, "false"),
            (r#"status != "Done""#, "true"),
            ("file.mtime > now() - '7d'", "true"),
            ("!completed", "true"),
            ("price > 0 && quantity > 0", "true"),
            ("urgent || important", "true"),
            (r#"if(price, price.toFixed(2) + " dollars")"#, "'12.50 dollars'"),
            ("(price / age).toFixed(2)", "'2.50'"),
            ("file.name.lower()", "'row.md'"),
            ("due_date.format('YYYY-MM-DD')", "'2024-12-15'"),
            ("tags.contains('urgent')", "true"),
            ("project.asFile().properties.status", "'Active'"),
            ("list(project)[0].asFile().properties.status", "'Active'"),
            ("tasks.map(value.asFile().properties.hours).reduce(acc + value, 0)", "5"),
            (r#"tasks.filter(value.asFile().properties.status != "Done").length"#, "1"),
            ("tasks.map(value.asFile().properties.status).unique()", "['Done', 'Working']"),
            ("file.backlinks.map(value.asFile().properties.hours).reduce(acc + value, 0)", "5"),
            (r#"start_date + "2w""#, "date('2024-12-15')"),
            (r#"if(due_date < now() && status != "Done", "Overdue", "")"#, "'Overdue'"),
            (r#"if(price, "$" + price.toFixed(2), "")"#, "'$12.50'"),
            ("tasks.length", "2"),
            ("(impact * urgency) / effort", "18"),
            (r#"first_name + " " + last_name"#, "'Ada Lovelace'"),
            ("monthlyUses * formula.Owned.round()", "18"),
        ],
    );
    for expr in ["formula.cycle_a", "formula.cycle_b"] {
        assert!(matches!(eval(&scope, expr), Value::Error(message) if message.contains("circular formula reference")));
    }
}

#[test]
fn scope_variables_and_collection_callbacks() {
    let vault = Fixture::new();
    let mut scope = vault.scope();
    let vars = BTreeMap::from([("values".into(), eval(&scope, "[2, 'not a number', 1, null, 2]"))]);
    scope.variables = Some(&vars);
    examples(
        &scope,
        &[
            ("values.mean().round(3)", "1.667"),
            ("values.filter(value.isType('number')).reduce(if(acc == null || value > acc, value, acc), null)", "2"),
            ("[10,20,30].filter(index > 0 && value < 30).map(value + index)", "[20]"),
            ("[3,4].reduce(acc + value * index, 10)", "14"),
            ("[3,4].map([7,9].map(value + index)[1] + value + index)", "[13,15]"),
        ],
    );
}

#[test]
fn error_values_and_byte_ranges() {
    let vault = Fixture::new();
    let scope = vault.scope();
    let error = parse("'é' + 🙂").unwrap_err();
    assert_eq!(error.range, 7..11);
    assert!(!error.message.is_empty());
    assert!(parse(&format!("{}1{}", "(".repeat(10_000), ")".repeat(10_000))).is_err());
    assert!(parse(&format!("1{}", "+1".repeat(10_000))).is_err());
    for input in ["/[/", "/x/gg", "2e+", "'unterminated", "foo(,1)"] {
        assert!(parse(input).is_err(), "{input}");
    }
    for input in [
        "true * 2",
        "unknown()",
        "[1][90]",
        "[2][1.1]",
        "[1][-1]",
        "missing.property",
        "2.toFixed()",
        "duration('2 decades')",
        "date('2024-02-30')",
        "1 / 0",
        "2 * duration('5h')",
        "[1,2].map(unknown(value))",
        "[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17].reduce([acc,acc], 0)",
        "'text'.repeat(1e20)",
        "date('2024-01-01') + duration('1e293M')",
        "date('2024-01-01') + duration('1e280d')",
    ] {
        assert!(matches!(eval(&scope, input), Value::Error(message) if !message.is_empty()), "{input}");
    }
}

#[test]
fn total_order_matches_display_sorting_and_equality() {
    let vault = Fixture::new();
    let scope = vault.scope();
    let actual =
        eval(&scope, "[null, 'Banana', file.mtime, 12, true, 'apple', -1, false, today(), 'ApPle', link('Project')]");
    let Value::List(items) = actual else { panic!("expected list") };
    let mut items = items.to_vec();
    items.sort_by(Value::compare);
    assert_eq!(
        Value::List(items.into()),
        eval(&scope, "[false, true, -1, 12, 'ApPle', 'apple', 'Banana', file.mtime, today(), this, null]")
    );
    assert!(Value::Number(-0.0).compare(&Value::Number(0.0)).is_eq());
    assert_eq!(Value::Null.display(), "");
    assert_eq!(eval(&scope, "[2, 'text', false]").display(), "2, text, false");
}
