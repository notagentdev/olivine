//! Tests of the model: the example files of the Obsidian pages, unknown keys, errors and edits.

use super::*;

fn read(text: &str) -> BaseFile {
    BaseFile::parse(text).unwrap()
}

/// Parses, writes, parses again: the two bases are one, and writing the second gives the same text.
fn round_trip(text: &str) -> BaseFile {
    let base = read(text);
    let written = base.to_yaml();
    let again = BaseFile::parse(&written).unwrap_or_else(|error| panic!("{error} in\n{written}"));
    assert_eq!(base, again, "the base changed in\n{written}");
    assert_eq!(written, again.to_yaml(), "writing is not stable");
    again
}

fn error_place(text: &str) -> String {
    match BaseFile::parse(text) {
        Ok(base) => panic!("this text is a base: {base:?}"),
        Err(error) => error.place,
    }
}

const SYNTAX_PAGE: &str = r#"filters:
  or:
    - file.hasTag("tag")
    - and:
        - file.hasTag("book")
        - file.hasLink("Textbook")
    - not:
        - file.hasTag("book")
        - file.inFolder("Required Reading")
formulas:
  formatted_price: 'if(price, price.toFixed(2) + " dollars")'
  ppu: "(price / age).toFixed(2)"
properties:
  status:
    displayName: Status
  formula.formatted_price:
    displayName: "Price"
  file.ext:
    displayName: Extension
summaries:
  customAverage: 'values.mean().round(3)'
views:
  - type: table
    name: "My table"
    limit: 10
    groupBy:
      property: note.age
      direction: DESC
    filters:
      and:
        - 'status != "done"'
        - or:
            - "formula.ppu > 5"
            - "price > 2.1"
    order:
      - file.name
      - file.ext
      - note.age
      - formula.ppu
      - formula.formatted_price
    summaries:
      formula.ppu: Average
"#;

#[test]
fn syntax_page_example() {
    let base = round_trip(SYNTAX_PAGE);

    let filter = base.filters.as_ref().unwrap();
    assert_eq!(
        filter,
        &Filter::Or(vec![
            Filter::Expr("file.hasTag(\"tag\")".to_string()),
            Filter::And(vec![
                Filter::Expr("file.hasTag(\"book\")".to_string()),
                Filter::Expr("file.hasLink(\"Textbook\")".to_string()),
            ]),
            Filter::Not(vec![
                Filter::Expr("file.hasTag(\"book\")".to_string()),
                Filter::Expr("file.inFolder(\"Required Reading\")".to_string()),
            ]),
        ])
    );

    assert_eq!(
        base.formulas,
        [
            ("formatted_price".to_string(), "if(price, price.toFixed(2) + \" dollars\")".to_string()),
            ("ppu".to_string(), "(price / age).toFixed(2)".to_string()),
        ]
    );
    assert_eq!(
        base.properties,
        [
            ("status".to_string(), Property { display_name: Some("Status".to_string()), extra: Vec::new() }),
            (
                "formula.formatted_price".to_string(),
                Property { display_name: Some("Price".to_string()), extra: Vec::new() },
            ),
            ("file.ext".to_string(), Property { display_name: Some("Extension".to_string()), extra: Vec::new() }),
        ]
    );
    assert_eq!(base.summaries, [("customAverage".to_string(), "values.mean().round(3)".to_string())]);
    assert_eq!(base.extra, []);

    let view = base.views.first().unwrap();
    assert_eq!(view.kind.as_deref(), Some("table"));
    assert_eq!(view.name.as_deref(), Some("My table"));
    assert_eq!(view.limit, Some(10));
    assert_eq!(
        view.filters,
        Some(Filter::And(vec![
            Filter::Expr("status != \"done\"".to_string()),
            Filter::Or(vec![Filter::Expr("formula.ppu > 5".to_string()), Filter::Expr("price > 2.1".to_string()),]),
        ]))
    );
    assert_eq!(view.group_by, Some(Sort { property: "note.age".to_string(), direction: Direction::Desc }));
    assert_eq!(view.group_order, None);
    assert_eq!(view.sort, []);
    assert_eq!(
        view.order,
        ["file.name", "file.ext", "note.age", "formula.ppu", "formula.formatted_price"].map(str::to_string).to_vec()
    );
    assert_eq!(view.summaries, [("formula.ppu".to_string(), "Average".to_string())]);
    assert_eq!(view.extra, []);

    assert_eq!(base.display_name("status"), Some("Status"));
    assert_eq!(base.display_name("file.ext"), Some("Extension"));
    assert_eq!(base.display_name("note.age"), None);
    assert_eq!(base.formula("ppu"), Some("(price / age).toFixed(2)"));
    assert_eq!(base.formula("missing"), None);
}

#[test]
fn task_tracker_file_round_trips() {
    let base = round_trip(
        r#"filters:
  and:
    - file.hasTag("task")
    - 'file.ext == "md"'

formulas:
  days_until_due: 'if(due, (date(due) - today()).days, "")'
  is_overdue: 'if(due, date(due) < today() && status != "done", false)'
  priority_label: 'if(priority == 1, "🔴 High", if(priority == 2, "🟡 Medium", "🟢 Low"))'

properties:
  note.status:
    displayName: Status
  formula.days_until_due:
    displayName: "Days Until Due"
  formula.priority_label:
    displayName: Priority

views:
  - type: table
    name: "Active Tasks"
    filters:
      and:
        - 'status != "done"'
    order:
      - file.name
      - status
      - formula.priority_label
      - due
      - formula.days_until_due
    groupBy:
      property: status
      direction: ASC
    sort:
      - property: due
        direction: ASC
      - property: file.name
        direction: ASC
    summaries:
      formula.days_until_due: Average

  - type: table
    name: "Completed"
    filters:
      and:
        - 'status == "done"'
    order:
      - file.name
      - completed_date
"#,
    );

    assert_eq!(base.formulas.len(), 3);
    assert_eq!(base.views.len(), 2);
    let active = base.views.first().unwrap();
    assert_eq!(active.group_by.as_ref().map(|group| group.property.as_str()), Some("status"));
    assert_eq!(active.group_by.as_ref().map(|group| group.direction), Some(Direction::Asc));
    assert_eq!(
        active.sort.iter().map(|sort| (sort.property.as_str(), sort.direction)).collect::<Vec<_>>(),
        [("due", Direction::Asc), ("file.name", Direction::Asc)]
    );
    assert_eq!(active.summaries, [("formula.days_until_due".to_string(), "Average".to_string())]);
    assert_eq!(base.views.get(1).and_then(|view| view.name.as_deref()), Some("Completed"));
}

#[test]
fn reading_list_file_round_trips() {
    let base = round_trip(
        r#"filters:
  or:
    - file.hasTag("book")
    - file.hasTag("article")

formulas:
  reading_time: 'if(pages, (pages * 2).toString() + " min", "")'
  status_icon: 'if(status == "reading", "📖", if(status == "done", "✅", "📚"))'
  year_read: 'if(finished_date, date(finished_date).year, "")'

properties:
  note.author:
    displayName: Author
  formula.status_icon:
    displayName: "Status"
  formula.reading_time:
    displayName: "Est. Time"

views:
  - type: cards
    name: "Library"
    order:
      - cover
      - file.name
      - author
      - formula.status_icon
    filters:
      not:
        - 'status == "dropped"'

  - type: table
    name: "Reading List"
    filters:
      and:
        - 'status == "to-read"'
    order:
      - file.name
      - author
      - pages
      - formula.reading_time
"#,
    );

    assert_eq!(base.formulas.len(), 3);
    let library = base.views.first().unwrap();
    assert_eq!(library.kind.as_deref(), Some("cards"));
    assert_eq!(library.filters, Some(Filter::Not(vec![Filter::Expr("status == \"dropped\"".to_string())])));
    assert_eq!(base.views.get(1).and_then(|view| view.kind.as_deref()), Some("table"));
}

#[test]
fn daily_notes_file_round_trips() {
    let base = round_trip(
        r#"filters:
  and:
    - file.inFolder("Daily Notes")
    - '/^\d{4}-\d{2}-\d{2}$/.matches(file.basename)'

formulas:
  word_estimate: '(file.size / 5).round(0)'
  day_of_week: 'date(file.basename).format("dddd")'

properties:
  formula.day_of_week:
    displayName: "Day"
  formula.word_estimate:
    displayName: "~Words"

views:
  - type: table
    name: "Recent Notes"
    limit: 30
    order:
      - file.name
      - formula.day_of_week
      - formula.word_estimate
      - file.mtime
"#,
    );

    let view = base.views.first().unwrap();
    assert_eq!(view.limit, Some(30));
    assert_eq!(view.order.len(), 4);
    assert_eq!(view.group_order, None);
}

#[test]
fn unknown_keys_keep_their_value_and_their_place() {
    let text = r#"cardSize: 200
filters: 'status == "active"'
properties:
  note.status:
    displayName: Status
    columnSize: 240
    sortable: false
views:
  - type: table
    name: "Tasks"
    limit: 5
    cardSize: 200
    columnSize:
      file.name: 300
      note.status: 120
"#;
    let base = round_trip(text);

    assert_eq!(base.extra, [("cardSize".to_string(), YamlOwned::Value(ScalarOwned::Integer(200)))]);
    let settings = base.property("note.status").unwrap();
    assert_eq!(settings.display_name.as_deref(), Some("Status"));
    assert_eq!(
        settings.extra,
        [
            ("columnSize".to_string(), YamlOwned::Value(ScalarOwned::Integer(240))),
            ("sortable".to_string(), YamlOwned::Value(ScalarOwned::Boolean(false))),
        ]
    );

    let view = base.views.first().unwrap();
    assert_eq!(view.option("cardSize"), Some(&YamlOwned::Value(ScalarOwned::Integer(200))));
    assert_eq!(view.option("nothing"), None);
    let columns = match view.option("columnSize") {
        Some(YamlOwned::Mapping(columns)) => columns,
        other => panic!("columnSize is {other:?}"),
    };
    assert_eq!(columns.get(&text_key("file.name")), Some(&YamlOwned::Value(ScalarOwned::Integer(300))));

    // The unknown keys are written after the known ones, at the top level and in the view.
    let written = base.to_yaml();
    assert!(written.find("views:").unwrap() < written.find("cardSize: 200").unwrap());
    assert!(written.find("limit: 5").unwrap() < written.find("cardSize: 200").unwrap());
    assert!(written.find("displayName: Status").unwrap() < written.find("columnSize: 240").unwrap());
    assert_eq!(written.matches("cardSize: 200").count(), 2);
}

#[test]
fn set_option_replaces_and_adds() {
    let mut base = read("views:\n  - type: table\n    name: A\n    cardSize: 200\n");
    let view = base.views.first_mut().unwrap();
    view.set_option("cardSize", YamlOwned::Value(ScalarOwned::Integer(260)));
    view.set_option("rowHeight", YamlOwned::Value(ScalarOwned::Integer(40)));

    let view = base.views.first().unwrap();
    assert_eq!(view.option("cardSize"), Some(&YamlOwned::Value(ScalarOwned::Integer(260))));
    assert_eq!(view.option("rowHeight"), Some(&YamlOwned::Value(ScalarOwned::Integer(40))));

    let base = round_trip(&base.to_yaml());
    let view = base.views.first().unwrap();
    assert_eq!(view.option("cardSize"), Some(&YamlOwned::Value(ScalarOwned::Integer(260))));
    assert_eq!(view.extra.len(), 2);
}

#[test]
fn typed_view_options_round_trip() {
    let mut base = read("views:\n  - cardSize: 200\n    badMap: {flag: true}\n");
    let view = base.views.first_mut().unwrap();
    assert_eq!(view.option_number("cardSize"), Some(200.));
    assert_eq!(view.option_numbers("badMap"), None);
    view.set_option_text("rowHeight", "tall");
    view.set_option_number("cardSize", 180.);
    view.set_option_bool("indentProperties", false);
    let sizes = [("file.name".to_owned(), 140.), ("status".to_owned(), 95.5)];
    view.set_option_numbers("columnSize", &sizes);

    let written = base.to_yaml();
    let again = round_trip(&written);
    assert_eq!(base, again);
    let view = again.views.first().unwrap();
    assert_eq!(view.option_text("rowHeight"), Some("tall"));
    assert_eq!(view.option_number("cardSize"), Some(180.));
    assert_eq!(view.option_bool("indentProperties"), Some(false));
    assert_eq!(view.option_numbers("columnSize"), Some(sizes.to_vec()));
    assert_eq!(view.option_text("indentProperties"), None);
    assert_eq!(view.option_number("rowHeight"), None);
    assert_eq!(view.option_bool("columnSize"), None);
    assert_eq!(view.option_numbers("cardSize"), None);
}

#[test]
fn a_filter_text_keeps_its_quotes() {
    let base = round_trip(
        r#"filters:
  and:
    - 'status != "done"'
    - 'if(price, price.toFixed(2) + " dollars")'
"#,
    );
    assert_eq!(
        base.filters,
        Some(Filter::And(vec![
            Filter::Expr("status != \"done\"".to_string()),
            Filter::Expr("if(price, price.toFixed(2) + \" dollars\")".to_string()),
        ]))
    );
}

#[test]
fn a_group_order_holds_null_and_can_be_empty() {
    let base = round_trip(
        r#"views:
  - type: kanban
    name: Projects
    groupBy:
      property: note.status
      direction: ASC
    groupOrder:
      - Planned
      - In progress
      - null
  - type: table
    name: All
    groupOrder: []
"#,
    );
    assert_eq!(
        base.views.first().and_then(|view| view.group_order.clone()),
        Some(vec![Some("Planned".to_string()), Some("In progress".to_string()), None])
    );
    assert_eq!(base.views.get(1).and_then(|view| view.group_order.clone()), Some(Vec::new()));
}

#[test]
fn a_view_without_a_name() {
    let base = round_trip("views:\n  - type: table\n    limit: 3\n");
    let view = base.views.first().unwrap();
    assert_eq!(view.name, None);
    assert_eq!(view.kind.as_deref(), Some("table"));
    assert_eq!(view.limit, Some(3));
}

#[test]
fn empty_and_comments_only_text_is_an_empty_base() {
    let empty = BaseFile::default();
    assert_eq!(BaseFile::parse("").unwrap(), empty);
    assert_eq!(BaseFile::parse("   \n\n").unwrap(), empty);
    assert_eq!(BaseFile::parse("# a comment\n# another\n").unwrap(), empty);
    assert_eq!(BaseFile::parse("---\n").unwrap(), empty);
}

#[test]
fn errors_name_the_place() {
    assert_eq!(error_place("views:\n  - [unclosed\n"), "the file");
    assert_eq!(error_place("views: a table\n"), "views");
    assert_eq!(error_place("views:\n  - a\n"), "views[0]");
    assert_eq!(error_place("filters:\n  and: []\n  or: []\n"), "filters");
    assert_eq!(
        error_place("views:\n  - type: table\n    groupBy:\n      property: a\n      direction: up\n"),
        "views[0].groupBy.direction"
    );
    assert_eq!(
        error_place(
            "views:\n  - type: table\n    sort:\n      - property: a\n        direction: ASC\n      - property: b\n"
        ),
        "views[0].sort[1].direction"
    );
    assert_eq!(error_place("views:\n  - type: 5\n"), "views[0].type");
    assert_eq!(error_place("views:\n  - type: table\n    limit: -1\n"), "views[0].limit");
    assert_eq!(error_place("formulas:\n  ppu: [1]\n"), "formulas.ppu");

    // The message says the same place as the error's `place`.
    let error =
        BaseFile::parse("views:\n  - type: table\n    groupBy:\n      property: a\n      direction: up\n").unwrap_err();
    assert_eq!(error.place, "views[0].groupBy.direction");
    assert_eq!(error.to_string(), "views[0].groupBy.direction: a direction is ASC or DESC");
}

#[test]
fn add_rename_remove_move_and_copy_a_view() {
    let mut base = read("views:\n  - type: table\n    name: A\n  - type: table\n    name: B\n");

    base.add_view(View { kind: Some("cards".to_string()), name: Some("C".to_string()), ..View::default() }).unwrap();
    assert_eq!(base.views.len(), 3);
    assert_eq!(base.views.get(2).and_then(|view| view.name.as_deref()), Some("C"));

    // A name is unique.
    let error = base.add_view(View { name: Some("A".to_string()), ..View::default() }).unwrap_err();
    assert_eq!(error.place, "views");
    let error = base.rename_view(2, "B").unwrap_err();
    assert_eq!(error.place, "views");
    // Renaming a view to its own name is not a clash.
    base.rename_view(2, "C").unwrap();

    base.rename_view(0, "Active").unwrap();
    assert_eq!(base.views.first().and_then(|view| view.name.as_deref()), Some("Active"));

    base.move_view(2, 0).unwrap();
    assert_eq!(base.views.first().and_then(|view| view.name.as_deref()), Some("C"));
    assert_eq!(base.move_view(9, 0).unwrap_err().place, "views[9]");

    base.copy_view(0, "Copy of C").unwrap();
    assert_eq!(base.views.len(), 4);
    assert_eq!(base.views.get(3).and_then(|view| view.name.as_deref()), Some("Copy of C"));
    assert_eq!(base.views.get(3).and_then(|view| view.kind.clone()), Some("cards".to_string()));
    assert_eq!(base.copy_view(0, "Active").unwrap_err().place, "views");

    let removed = base.remove_view(3).unwrap();
    assert_eq!(removed.name.as_deref(), Some("Copy of C"));
    assert_eq!(base.remove_view(9), None);
    assert_eq!(base.views.len(), 3);

    let base = round_trip(&base.to_yaml());
    let names: Vec<Option<&str>> = base.views.iter().map(|view| view.name.as_deref()).collect();
    assert_eq!(names, [Some("C"), Some("Active"), Some("B")]);
}

#[test]
fn set_the_filter_sort_group_group_order_order_limit_and_summaries() {
    let mut base = read("views:\n  - type: table\n    name: A\n");
    base.filters = Some(Filter::Expr("file.hasTag(\"x\")".to_string()));
    let view = base.views.first_mut().unwrap();
    view.filters = Some(Filter::Or(vec![Filter::Expr("a".to_string()), Filter::Expr("b".to_string())]));
    view.sort = vec![
        Sort { property: "due".to_string(), direction: Direction::Asc },
        Sort { property: "file.name".to_string(), direction: Direction::Desc },
    ];
    view.group_by = Some(Sort { property: "status".to_string(), direction: Direction::Asc });
    view.group_order = Some(vec![Some("Open".to_string()), None]);
    view.order = vec!["file.name".to_string(), "status".to_string()];
    view.limit = Some(25);
    view.summaries = vec![("formula.x".to_string(), "Average".to_string())];

    let base = round_trip(&base.to_yaml());
    let view = base.views.first().unwrap();
    assert_eq!(base.filters, Some(Filter::Expr("file.hasTag(\"x\")".to_string())));
    assert_eq!(view.filters, Some(Filter::Or(vec![Filter::Expr("a".to_string()), Filter::Expr("b".to_string())])));
    assert_eq!(view.sort.len(), 2);
    assert_eq!(view.sort.get(1).map(|sort| sort.direction), Some(Direction::Desc));
    assert_eq!(view.group_by.as_ref().map(|group| group.property.as_str()), Some("status"));
    assert_eq!(view.group_order, Some(vec![Some("Open".to_string()), None]));
    assert_eq!(view.order, ["file.name", "status"].map(str::to_string).to_vec());
    assert_eq!(view.limit, Some(25));
    assert_eq!(view.summaries, [("formula.x".to_string(), "Average".to_string())]);
}

#[test]
fn add_rename_and_remove_a_formula() {
    let mut base = read(
        r#"formulas:
  ppu: '(price / age).toFixed(2)'
properties:
  formula.ppu:
    displayName: "Price per unit"
views:
  - type: table
    name: A
    groupBy:
      property: formula.ppu
      direction: ASC
    sort:
      - property: formula.ppu
        direction: DESC
    order:
      - file.name
      - formula.ppu
      - total
    summaries:
      formula.ppu: Average
"#,
    );

    base.add_formula("total", "price * age").unwrap();
    assert_eq!(base.formula("total"), Some("price * age"));
    assert_eq!(base.add_formula("total", "1").unwrap_err().place, "formulas.total");

    // A rename follows `formula.ppu` into the order, the sort, the group, the summaries and the properties.
    base.rename_formula("ppu", "unit_price").unwrap();
    assert_eq!(base.formula("ppu"), None);
    assert_eq!(base.formula("unit_price"), Some("(price / age).toFixed(2)"));
    let view = base.views.first().unwrap();
    assert_eq!(view.order, ["file.name", "formula.unit_price", "total"].map(str::to_string).to_vec());
    assert_eq!(view.sort.first().map(|sort| sort.property.as_str()), Some("formula.unit_price"));
    assert_eq!(view.group_by.as_ref().map(|group| group.property.as_str()), Some("formula.unit_price"));
    assert_eq!(view.summaries, [("formula.unit_price".to_string(), "Average".to_string())]);
    assert_eq!(base.properties.first().map(|(name, _)| name.as_str()), Some("formula.unit_price"));
    assert_eq!(base.display_name("formula.unit_price"), Some("Price per unit"));

    let error = base.rename_formula("missing", "other").unwrap_err();
    assert_eq!(error.place, "formulas.missing");
    assert_eq!(base.rename_formula("total", "unit_price").unwrap_err().place, "formulas.unit_price");

    base.remove_formula("total");
    assert_eq!(base.formula("total"), None);
    assert_eq!(base.formulas.len(), 1);

    let base = round_trip(&base.to_yaml());
    let view = base.views.first().unwrap();
    assert_eq!(view.order, ["file.name", "formula.unit_price", "total"].map(str::to_string).to_vec());
}

#[test]
fn set_a_display_name() {
    let mut base = read("properties:\n  status:\n    displayName: Status\n    columnSize: 200\n");
    base.set_display_name("status", "State");
    base.set_display_name("note.age", "Age");

    let settings = base.property("status").unwrap();
    assert_eq!(settings.display_name.as_deref(), Some("State"));
    assert_eq!(settings.extra.len(), 1, "the unknown key of a property stays");
    assert_eq!(base.display_name("note.age"), Some("Age"));

    let base = round_trip(&base.to_yaml());
    assert_eq!(base.display_name("status"), Some("State"));
    assert_eq!(base.display_name("note.age"), Some("Age"));
}

#[test]
fn add_rename_and_remove_a_top_level_summary() {
    let mut base = read("summaries:\n  customAverage: 'values.mean().round(3)'\n");
    base.add_summary("total", "values.sum()").unwrap();
    assert_eq!(base.add_summary("total", "1").unwrap_err().place, "summaries.total");

    base.rename_summary("customAverage", "mean").unwrap();
    assert_eq!(
        base.summaries,
        [("mean".to_string(), "values.mean().round(3)".to_string()), ("total".to_string(), "values.sum()".to_string()),]
    );

    base.remove_summary("mean");
    assert_eq!(base.summaries, [("total".to_string(), "values.sum()".to_string())]);
    assert_eq!(base.rename_summary("mean", "mean2").unwrap_err().place, "summaries.mean");
}

#[test]
fn a_written_file_has_the_known_keys_in_order() {
    let base = read(
        r#"views:
  - type: table
    name: A
summaries:
  s: '1'
properties:
  p:
    displayName: P
formulas:
  f: '1'
filters: 'true'
zz: last
"#,
    );
    let written = base.to_yaml();
    let places: Vec<usize> = ["filters:", "formulas:", "properties:", "summaries:", "views:", "zz:"]
        .iter()
        .map(|key| written.find(key).unwrap_or_else(|| panic!("no {key} in\n{written}")))
        .collect();
    let mut sorted = places.clone();
    sorted.sort_unstable();
    assert_eq!(places, sorted);
    round_trip(&written);
}

#[test]
fn a_sequence_of_views_written_by_hand_reads() {
    // The emitter writes a list of mappings compactly; that text reads back as the same base.
    let base = read("views:\n  - type: table\n    name: A\n    order: [file.name, status]\n");
    let written = base.to_yaml();
    assert!(written.contains("- type: table"), "{written}");
    assert_eq!(BaseFile::parse(&written).unwrap(), base);
}

fn text_key(text: &str) -> YamlOwned {
    YamlOwned::Value(ScalarOwned::String(text.to_string()))
}

#[test]
fn a_scalar_that_looks_like_a_number_stays_text() {
    let base = read("views:\n  - type: table\n    name: \"200\"\n    order:\n      - \"200\"\n");
    let written = base.to_yaml();
    assert!(written.contains("\"200\""), "{written}");
    let again = BaseFile::parse(&written).unwrap();
    assert_eq!(again.views.first().and_then(|view| view.name.as_deref()), Some("200"));
    assert_eq!(again, base);
}
