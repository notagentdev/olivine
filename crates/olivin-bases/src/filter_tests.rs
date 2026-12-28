use olivin_core::VaultPath;
use olivin_markdown::PropertyValue::{self, Checkbox, Date, List, Number, Text};
use olivin_vault::{Moment, parse_date};

use super::Operand::{Bool, Expression, Link};
use super::Operator::*;
use super::*;
use crate::model::{BaseFile, Filter, View};
use crate::{FileRecord, LinkRef, query};

struct Vault(Vec<FileRecord>);

impl Files for Vault {
    fn all(&self) -> &[FileRecord] {
        &self.0
    }

    fn get(&self, path: &VaultPath) -> Option<&FileRecord> {
        self.0.iter().find(|file| &file.path == path)
    }

    fn resolve(&self, target: &str, _: &VaultPath) -> Option<VaultPath> {
        self.0
            .iter()
            .find(|file| {
                file.path.as_str() == target
                    || file.path.stem() == target
                    || file.path.as_str() == format!("{target}.md")
            })
            .map(|file| file.path.clone())
    }

    fn backlinks(&self, _: &VaultPath) -> Vec<VaultPath> {
        Vec::new()
    }
}

fn now() -> Moment {
    Moment { date: parse_date("2026-01-05", "YYYY-MM-DD").unwrap(), hour: 12, minute: 0, second: 0 }
}

fn text(value: &str) -> PropertyValue {
    Text(value.into())
}

fn list(items: &[&str]) -> PropertyValue {
    List(items.iter().map(|item| (*item).to_owned()).collect())
}

fn record(path: &str, tags: &[&str], properties: Vec<(&str, PropertyValue)>, links: &[&str]) -> FileRecord {
    FileRecord {
        path: VaultPath::new(path).unwrap(),
        size: 10,
        created: Some(now()),
        modified: Some(now()),
        properties: properties.into_iter().map(|(key, value)| (key.to_owned(), value)).collect(),
        tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
        links: links
            .iter()
            .map(|target| LinkRef {
                target: (*target).to_owned(),
                display: None,
                path: VaultPath::new(&format!("{target}.md")),
                embed: false,
            })
            .collect(),
    }
}

fn vault() -> Vault {
    Vault(vec![
        record(
            "A.md",
            &["project/web", "urgent"],
            vec![
                ("status", text("Done")),
                ("rating", Number(5.)),
                ("due", Date("2026-01-01".into())),
                ("done", Checkbox(true)),
                ("categories", list(&["Fiction", "Poetry"])),
                ("related", list(&["[[B]]"])),
                ("tags", list(&["project/web", "urgent"])),
            ],
            &["Work/B"],
        ),
        record(
            "Work/B.md",
            &["home"],
            vec![
                ("status", text("Open draft")),
                ("rating", Number(2.)),
                ("due", Date("2026-02-01".into())),
                ("done", Checkbox(false)),
                ("categories", list(&["Fiction"])),
                ("related", list(&["[[A]]"])),
            ],
            &[],
        ),
        record("Work/Sub/C.md", &[], vec![], &[]),
    ])
}

fn rows(files: &Vault, expression: &str) -> Vec<String> {
    let base = BaseFile { filters: Some(Filter::Expr(expression.into())), ..BaseFile::default() };
    let result = query::run(&base, &View::default(), &[], files, None, now(), "");
    assert!(result.problems.is_empty(), "{expression}: {:?}", result.problems);
    result.groups.iter().flat_map(|group| &group.rows).map(|row| row.path.stem().to_owned()).collect()
}

fn t(value: &str) -> Operand {
    Operand::Text(value.into())
}

fn n(value: f64) -> Operand {
    Operand::Number(value)
}

fn d(value: &str) -> Operand {
    Operand::Date(value.into())
}

fn l(value: &str) -> Operand {
    Link(value.into())
}

/// Every operator of every kind: the text the picker writes, the row read back from it, and the rows it selects.
#[test]
fn every_operator_of_every_kind_writes_reads_and_selects() {
    let files = vault();
    let cases: Vec<(&str, Kind, Operator, Vec<Operand>, &str, &[&str])> = vec![
        ("status", Kind::Text, Is, vec![t("Done")], r#"status == "Done""#, &["A"]),
        ("status", Kind::Text, IsNot, vec![t("Done")], r#"status != "Done""#, &["B", "C"]),
        ("status", Kind::Text, Contains, vec![t("draft")], r#"status.contains("draft")"#, &["B"]),
        ("status", Kind::Text, DoesNotContain, vec![t("draft")], r#"!status.contains("draft")"#, &["A", "C"]),
        ("status", Kind::Text, StartsWith, vec![t("Open")], r#"status.startsWith("Open")"#, &["B"]),
        ("status", Kind::Text, EndsWith, vec![t("draft")], r#"status.endsWith("draft")"#, &["B"]),
        ("status", Kind::Text, IsEmpty, vec![], "status.isEmpty()", &["C"]),
        ("status", Kind::Text, IsNotEmpty, vec![], "!status.isEmpty()", &["A", "B"]),
        ("rating", Kind::Number, Equal, vec![n(5.)], "rating == 5", &["A"]),
        ("rating", Kind::Number, NotEqual, vec![n(5.)], "rating != 5", &["B", "C"]),
        ("rating", Kind::Number, Less, vec![n(3.)], "rating < 3", &["B"]),
        ("rating", Kind::Number, LessOrEqual, vec![n(5.)], "rating <= 5", &["A", "B"]),
        ("rating", Kind::Number, Greater, vec![n(2.)], "rating > 2", &["A"]),
        ("rating", Kind::Number, GreaterOrEqual, vec![n(2.5)], "rating >= 2.5", &["A"]),
        ("rating", Kind::Number, IsEmpty, vec![], "rating.isEmpty()", &["C"]),
        ("rating", Kind::Number, IsNotEmpty, vec![], "!rating.isEmpty()", &["A", "B"]),
        ("due", Kind::Date, On, vec![d("2026-01-01")], r#"due == date("2026-01-01")"#, &["A"]),
        ("due", Kind::Date, NotOn, vec![d("2026-01-01")], r#"due != date("2026-01-01")"#, &["B", "C"]),
        ("due", Kind::Date, Before, vec![d("2026-01-15")], r#"due < date("2026-01-15")"#, &["A"]),
        ("due", Kind::Date, OnOrBefore, vec![d("2026-02-01")], r#"due <= date("2026-02-01")"#, &["A", "B"]),
        ("due", Kind::Date, After, vec![d("2026-01-15")], r#"due > date("2026-01-15")"#, &["B"]),
        ("due", Kind::Date, OnOrAfter, vec![d("2026-01-01")], r#"due >= date("2026-01-01")"#, &["A", "B"]),
        ("due", Kind::Date, IsEmpty, vec![], "due.isEmpty()", &["C"]),
        ("due", Kind::Date, IsNotEmpty, vec![], "!due.isEmpty()", &["A", "B"]),
        ("done", Kind::Checkbox, Is, vec![Bool(true)], "done == true", &["A"]),
        ("done", Kind::Checkbox, IsNot, vec![Bool(true)], "done != true", &["B", "C"]),
        ("categories", Kind::List, Contains, vec![t("Poetry")], r#"categories.contains("Poetry")"#, &["A"]),
        ("categories", Kind::List, DoesNotContain, vec![t("Poetry")], r#"!categories.contains("Poetry")"#, &["B", "C"]),
        (
            "categories",
            Kind::List,
            ContainsAny,
            vec![t("Poetry"), t("Fiction")],
            r#"categories.containsAny("Poetry", "Fiction")"#,
            &["A", "B"],
        ),
        (
            "categories",
            Kind::List,
            ContainsAll,
            vec![t("Poetry"), t("Fiction")],
            r#"categories.containsAll("Poetry", "Fiction")"#,
            &["A"],
        ),
        (
            "categories",
            Kind::List,
            ContainsNone,
            vec![t("Poetry")],
            r#"!categories.containsAny("Poetry")"#,
            &["B", "C"],
        ),
        ("categories", Kind::List, IsEmpty, vec![], "categories.isEmpty()", &["C"]),
        ("categories", Kind::List, IsNotEmpty, vec![], "!categories.isEmpty()", &["A", "B"]),
        ("file", Kind::File, Is, vec![l("Work/B")], r#"file == link("Work/B")"#, &["B"]),
        ("file", Kind::File, IsNot, vec![l("Work/B")], r#"file != link("Work/B")"#, &["A", "C"]),
        ("file", Kind::File, InFolder, vec![t("Work")], r#"file.inFolder("Work")"#, &["B", "C"]),
        ("file", Kind::File, NotInFolder, vec![t("Work")], r#"!file.inFolder("Work")"#, &["A"]),
        ("file", Kind::File, HasProperty, vec![t("rating")], r#"file.hasProperty("rating")"#, &["A", "B"]),
        ("file", Kind::File, DoesNotHaveProperty, vec![t("rating")], r#"!file.hasProperty("rating")"#, &["C"]),
        ("file.tags", Kind::Tags, HasTag, vec![t("project")], r#"file.hasTag("project")"#, &["A"]),
        ("file.tags", Kind::Tags, DoesNotHaveTag, vec![t("project")], r#"!file.hasTag("project")"#, &["B", "C"]),
        (
            "file.tags",
            Kind::Tags,
            ContainsAny,
            vec![t("home"), t("urgent")],
            r#"file.tags.containsAny("home", "urgent")"#,
            &["A", "B"],
        ),
        (
            "file.tags",
            Kind::Tags,
            ContainsAll,
            vec![t("urgent"), t("project/web")],
            r#"file.tags.containsAll("urgent", "project/web")"#,
            &["A"],
        ),
        ("file.tags", Kind::Tags, ContainsNone, vec![t("home")], r#"!file.tags.containsAny("home")"#, &["A", "C"]),
        ("file.tags", Kind::Tags, IsEmpty, vec![], "file.tags.isEmpty()", &["C"]),
        ("file.tags", Kind::Tags, IsNotEmpty, vec![], "!file.tags.isEmpty()", &["A", "B"]),
        ("tags", Kind::Tags, HasTag, vec![t("urgent")], r#"tags.contains("urgent")"#, &["A"]),
        ("tags", Kind::Tags, DoesNotHaveTag, vec![t("urgent")], r#"!tags.contains("urgent")"#, &["B", "C"]),
        ("related", Kind::Links, LinksTo, vec![l("B")], r#"related.contains(link("B"))"#, &["A"]),
        ("related", Kind::Links, DoesNotLinkTo, vec![l("B")], r#"!related.contains(link("B"))"#, &["B", "C"]),
        (
            "related",
            Kind::Links,
            ContainsAny,
            vec![l("A"), l("B")],
            r#"related.containsAny(link("A"), link("B"))"#,
            &["A", "B"],
        ),
        ("related", Kind::Links, ContainsAll, vec![l("A")], r#"related.containsAll(link("A"))"#, &["B"]),
        ("related", Kind::Links, ContainsNone, vec![l("A")], r#"!related.containsAny(link("A"))"#, &["A", "C"]),
        ("related", Kind::Links, IsEmpty, vec![], "related.isEmpty()", &["C"]),
        ("related", Kind::Links, IsNotEmpty, vec![], "!related.isEmpty()", &["A", "B"]),
        ("file.links", Kind::Links, LinksTo, vec![l("Work/B")], r#"file.hasLink(link("Work/B"))"#, &["A"]),
        ("file.links", Kind::Links, DoesNotLinkTo, vec![l("Work/B")], r#"!file.hasLink(link("Work/B"))"#, &["B", "C"]),
    ];
    let mut covered = Vec::new();
    for (property, kind, operator, values, expected, selected) in cases {
        assert_eq!(super::kind(property, &files), kind, "{property}");
        assert!(operators(kind).contains(&operator), "{operator:?} is not an operator of {kind:?}");
        covered.push((kind, operator));
        let condition = Condition { property: property.into(), operator, values };
        assert_eq!(condition.expression(), expected, "picker to text");
        assert_eq!(read(expected, |name| super::kind(name, &files)), Some(condition), "text to picker: {expected}");
        assert_eq!(rows(&files, expected), selected.to_vec(), "rows of {expected}");
    }
    for kind in [Kind::Text, Kind::Number, Kind::Date, Kind::Checkbox, Kind::List, Kind::File, Kind::Tags, Kind::Links]
    {
        for operator in operators(kind) {
            assert!(covered.contains(&(kind, *operator)), "{kind:?} {operator:?} has no case");
        }
    }
}

#[test]
fn expressions_the_picker_cannot_show_stay_expressions() {
    let files = vault();
    let kind = |name: &str| super::kind(name, &files);
    for text in [
        r#"status == "a" || rating > 2"#,
        "status",
        r#"file.hasTag("a", "b")"#,
        r#"status.lower() == "done""#,
        "!(rating > 2)",
        r#"rating.contains("x")"#,
        "status ==",
        r#"this.file.hasLink(file)"#,
    ] {
        assert_eq!(read(text, kind), None, "{text}");
    }
}

#[test]
fn values_that_are_expressions_and_names_that_need_quotes_round_trip() {
    let files = vault();
    let kind = |name: &str| super::kind(name, &files);
    let condition = read(r#"file.mtime > now() - "7 days""#, kind).unwrap();
    assert_eq!(condition.operator, After);
    assert_eq!(condition.values, vec![Expression(r#"now() - "7 days""#.into())]);
    assert_eq!(condition.expression(), r#"file.mtime > now() - "7 days""#);

    let spaced = Condition { property: "due date".into(), operator: IsEmpty, values: vec![] };
    assert_eq!(spaced.expression(), r#"note["due date"].isEmpty()"#);
    assert_eq!(read(&spaced.expression(), kind).unwrap().property, "note.due date");
    let formula = Condition { property: "formula.Type icon".into(), operator: Is, values: vec![t("pin")] };
    assert_eq!(formula.expression(), r#"formula["Type icon"] == "pin""#);
    assert_eq!(read(&formula.expression(), kind), Some(formula));
    let negative = Condition { property: "rating".into(), operator: Greater, values: vec![n(-1.5)] };
    assert_eq!(read(&negative.expression(), kind), Some(negative));
    let quoted = Condition { property: "status".into(), operator: Is, values: vec![t("say \"hi\"\\")] };
    assert_eq!(read(&quoted.expression(), kind), Some(quoted));
}

#[test]
fn print_gives_text_that_parses_to_the_same_tree() {
    for text in [
        "(a + b) * c - -d",
        r#"list(type)[0].asFile().properties["icon"]"#,
        "a || b && !c",
        r#"[1, "x", null, true]"#,
        "a - (b - c)",
        r#"/ab+c/i.matches(x)"#,
        r#"{"k": 1}"#,
    ] {
        let expr = parse(text).unwrap();
        assert_eq!(parse(&print(&expr)).unwrap(), expr, "{text} printed as {}", print(&expr));
    }
}

#[test]
fn pickers_offer_the_values_of_the_vault() {
    let files = vault();
    assert_eq!(choices(Picker::Folders, "file", &files), vec!["Work", "Work/Sub"]);
    assert_eq!(choices(Picker::Tags, "file.tags", &files), vec!["home", "project/web", "urgent"]);
    assert_eq!(choices(Picker::Files, "file", &files), vec!["A.md", "Work/B.md", "Work/Sub/C.md"]);
    assert_eq!(choices(Picker::Values, "categories", &files), vec!["Fiction", "Poetry"]);
    assert_eq!(choices(Picker::Values, "note.status", &files), vec!["Done", "Open draft"]);
    assert!(choices(Picker::Properties, "file", &files).contains(&"rating".to_owned()));
    assert_eq!(Is.picker(Kind::Text), Picker::Values);
    assert_eq!(Contains.picker(Kind::Text), Picker::Text);
    assert_eq!(On.picker(Kind::Date), Picker::Date);
    assert_eq!(Is.picker(Kind::Checkbox), Picker::Checkbox);
    assert_eq!(InFolder.picker(Kind::File), Picker::Folders);
    assert_eq!(IsEmpty.picker(Kind::List), Picker::None);
    assert_eq!(Operand::from_picked("[[B]]", Picker::Values), l("B"));
    assert_eq!(Operand::from_picked("Work/B.md", Picker::Files), l("Work/B"));
    assert_eq!(Operand::from_picked("2026-01-02", Picker::Date), d("2026-01-02"));
    assert_eq!(Operand::from_picked("today()", Picker::Date), Expression("today()".into()));
    assert_eq!(Operand::from_picked("4", Picker::Number), n(4.));
    assert_eq!(Operand::from_picked("true", Picker::Checkbox), Bool(true));
}
