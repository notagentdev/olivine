use std::time::Instant;

use olivin_core::VaultPath;

use crate::{PropertyCount, PropertyFact, PropertyKind, Query, SearchIndex};

fn path(name: &str) -> VaultPath {
    VaultPath::new(&format!("{name}.md")).unwrap()
}

fn fact(key: &str, kind: PropertyKind, values: &[&str]) -> PropertyFact {
    PropertyFact { key: key.into(), kind, values: values.iter().map(|value| (*value).into()).collect() }
}

fn count(key: &str, kind: Option<PropertyKind>, notes: u32) -> PropertyCount {
    PropertyCount { key: key.into(), kind, notes }
}

#[test]
fn counts_in_name_order_and_uses_the_spelling_in_the_first_path() {
    let mut index = SearchIndex::new();
    let (a, b, c) = (path("a"), path("b"), path("c"));
    index.set_properties(&b, vec![fact("Status", PropertyKind::Text, &["draft"])]);
    index.set_properties(&c, vec![fact("due", PropertyKind::Date, &["2026-03-04"])]);
    index.set_properties(
        &a,
        vec![fact("status", PropertyKind::Text, &["done"]), fact("STATUS", PropertyKind::Text, &["other"])],
    );
    assert_eq!(
        index.properties(),
        [count("due", Some(PropertyKind::Date), 1), count("status", Some(PropertyKind::Text), 2),]
    );
    assert_eq!(index.with_property("STATUS"), [a, b]);
}

#[test]
fn replaces_and_removes_facts_without_changing_a_clone() {
    let mut index = SearchIndex::new();
    let (a, b) = (path("a"), path("b"));
    index.set_properties(&a, vec![fact("status", PropertyKind::Text, &["done"])]);
    index.set_properties(&b, vec![fact("Status", PropertyKind::Number, &["1"])]);
    let copy = index.clone();
    assert_eq!(copy.properties(), [count("status", None, 2)]);
    index.set_properties(&a, vec![fact("due", PropertyKind::DateTime, &["2026-03-04T22:00:00"])]);
    assert_eq!(index.with_property("status"), std::slice::from_ref(&b));
    assert_eq!(
        index.properties(),
        [count("due", Some(PropertyKind::DateTime), 1), count("Status", Some(PropertyKind::Number), 1),]
    );
    index.remove(&a);
    index.set_properties(&b, Vec::new());
    assert!(index.properties().is_empty());
    assert!(index.with_property("due").is_empty());
    assert_eq!(copy.properties(), [count("status", None, 2)]);
    assert_eq!(copy.with_property("status"), [a, b]);
}

#[test]
fn query_property_terms_match_the_facts_not_the_text() {
    let mut index = SearchIndex::new();
    for (name, facts) in [
        ("a", vec![fact("Status", PropertyKind::Text, &["Work DONE"])]),
        ("b", vec![fact("status", PropertyKind::Text, &["draft"])]),
        (
            "c",
            vec![
                fact("due", PropertyKind::Date, &["2026-03-04"]),
                fact("due date", PropertyKind::Date, &["2026-03-04"]),
                fact("tags", PropertyKind::List, &["task", "Ideas"]),
                fact("a:b]", PropertyKind::Text, &["a:b] c"]),
                fact("a\"b\\c", PropertyKind::Other, &[]),
            ],
        ),
        ("d", vec![]),
    ] {
        index.set(path(name), "[status] [status:Draft [a:b]tail");
        index.set_properties(&path(name), facts);
    }
    for (query, expected) in [
        ("[status]", "a b"),
        ("[STATUS:done]", "a"),
        ("-[status]", "c d"),
        ("[status] OR [due]", "a b c"),
        ("[status] file:b", "b"),
        (r#"["due date":2026]"#, "c"),
        ("[tags:idea]", "c"),
        (r#"["a:b]":"a:b] c"]"#, "c"),
        (r#"["a\"b\\c"]"#, "c"),
        ("[status:Draft", "a b c d"),
        ("[a:b]tail", "a b c d"),
        ("[stat]", ""),
    ] {
        let expected: Vec<_> = expected.split_whitespace().map(path).collect();
        assert_eq!(index.matching(&Query::parse(query)), expected, "{query}");
        let results: Vec<_> = index.search(query, 10).into_iter().map(|result| result.path).collect();
        assert_eq!(results, expected, "{query}");
    }
    assert!(index.search("[status]", 10).iter().all(|result| result.lines.is_empty()));
}

#[test]
#[ignore = "manual property count benchmark"]
fn property_count_benchmark() {
    let mut index = SearchIndex::new();
    for i in 0..10_000 {
        index.set_properties(
            &path(&format!("note-{i}")),
            (0..5).map(|k| fact(&format!("property-{k}"), PropertyKind::Text, &["draft"])).collect(),
        );
    }
    for label in ["first", "unchanged"] {
        let start = Instant::now();
        let counts = index.properties();
        eprintln!("{label}: {:?}", start.elapsed());
        assert_eq!(counts.len(), 5);
        assert!(counts.iter().all(|count| count.notes == 10_000));
    }
}
