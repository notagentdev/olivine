use olivin_markdown::{PropertyValue as V, properties, remove_property, rename_property, set_property};

fn get(text: &str) -> Vec<V> {
    properties(text).into_iter().map(|p| p.value).collect()
}

#[test]
fn renaming_a_quoted_key_preserves_the_list_and_crlf() {
    let text = "---\r\n'項:目':\r\n  - café\r\n  - 東京\r\nx: 1\r\n---\r\nbody";
    let edited = rename_property(text, "項:目", "new:key").unwrap().apply(text).unwrap();
    assert_eq!(get(&edited), get(text));
    assert!(edited.ends_with(":\r\n  - café\r\n  - 東京\r\nx: 1\r\n---\r\nbody"));
    let removed = remove_property(&edited, "new:key").unwrap().apply(&edited).unwrap();
    assert_eq!(removed, "---\r\nx: 1\r\n---\r\nbody");
}

#[test]
fn setting_then_removing_a_property_preserves_an_unclosed_header() {
    let text = "---\r\nx: old\r\n# body";
    let edited = set_property(text, "x", &V::Checkbox(true)).apply(text).unwrap();
    assert_eq!(get(&edited), [V::Checkbox(true)]);
    assert_eq!(remove_property(&edited, "x").unwrap().apply(&edited).unwrap(), text);
}

#[test]
fn malformed_dates_and_unclosed_lists_stay_text() {
    for value in ["202x-02-01", "2024-01-02Z", "2024-01-02T24:00", "2024-01-02T10:20:60", "['open]"] {
        assert_eq!(get(&format!("---\nwhen: {value}\n---")), [V::Text(value.into())]);
    }
}

#[test]
fn quoted_scalars_decode_known_escapes_and_preserve_unknown_ones() {
    let text = r#"---
value: "\r\"\\\q\"
aliases:
---"#;
    assert_eq!(get(text), [V::Text("\r\"\\\\q\\".into()), V::List(vec![])]);
}

#[test]
fn special_keys_coerce_scalars_to_lists_and_other_yaml_keeps_its_layout() {
    for (value, item) in [(V::Number(12.), "12"), (V::Checkbox(false), "false")] {
        let edited = set_property("", "aliases", &value).apply("").unwrap();
        assert_eq!(get(&edited), [V::List(vec![item.into()])]);
    }
    let edited = set_property("", "map", &V::Other(" {a: 1}".into())).apply("").unwrap();
    assert!(edited.contains("map: {a: 1}\n---"));
}

#[test]
fn values_are_typed() {
    assert_eq!(
        get(
            "---\na: hello\nb: 'it''s'\nc: \"a\\nb\"\nd: 12\ne: true\nf: 2024-02-29\ng: 2024-01-02T12:30\nh:\ni: null\n---\n"
        ),
        vec![
            V::Text("hello".into()),
            V::Text("it's".into()),
            V::Text("a\nb".into()),
            V::Number(12.0),
            V::Checkbox(true),
            V::Date("2024-02-29".into()),
            V::DateTime("2024-01-02T12:30".into()),
            V::Text("".into()),
            V::Text("".into())
        ]
    );
}

#[test]
fn lists_and_special_keys_are_read() {
    assert_eq!(
        get("---\na: [a, \"b, c\", 3]\nb:\n- a\n- b\nc:\n  - x\ntags: a, b\naliases: \"A, B\"\n---\n"),
        vec![
            V::List(vec!["a".into(), "b, c".into(), "3".into()]),
            V::List(vec!["a".into(), "b".into()]),
            V::List(vec!["x".into()]),
            V::List(vec!["a".into(), "b".into()]),
            V::List(vec!["A, B".into()])
        ]
    );
}

#[test]
fn edits_preserve_other_entries_and_body() {
    let source = "---\r\na: 1\r\n# comment\r\nb:\r\n  nested: x\r\nc: old\r\n---\r\nbody";
    let edited = set_property(source, "a", &V::Text("new".into())).apply(source).unwrap();
    assert_eq!(edited, source.replacen("a: 1", "a: new", 1));
    assert!(matches!(get(&edited).get(1), Some(V::Other(_))));
    assert_eq!(rename_property(&edited, "a", "c"), None);
    assert!(rename_property(&edited, "a", "new key").unwrap().apply(&edited).unwrap().contains("new key: new"));
    assert!(remove_property(&edited, "b").unwrap().apply(&edited).unwrap().contains("c: old"));
    assert_eq!(remove_property("---\na: 1\n---\nbody", "a").unwrap().apply("---\na: 1\n---\nbody").unwrap(), "body");
}

#[test]
fn generated_values_round_trip_without_changing_other_entries() {
    let texts = [
        "",
        "true",
        "null",
        "12",
        "2024-01-02",
        " space ",
        "-a",
        "?a",
        ":a",
        ",a",
        "[a",
        "]a",
        "{a",
        "}a",
        "#a",
        "&a",
        "*a",
        "!a",
        "|a",
        ">a",
        "'a",
        "\"a",
        "%a",
        "@a",
        "`a",
        "a: b",
        "a # b",
        "a\nb",
        "a\tb",
        "a\\b",
        "é",
    ];
    let mut state = 17_u64;
    for i in 0..2000 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let t = texts[(state as usize) % texts.len()].to_owned();
        let key = format!("k{t}");
        let value = match i % 6 {
            0 => V::Text(t),
            1 => V::List(vec![t]),
            2 => V::Number((state % 10000) as f64),
            3 => V::Checkbox(state & 1 == 0),
            4 => V::Date("2024-01-02".into()),
            _ => V::DateTime("2024-01-02T12:34".into()),
        };
        let other = V::Text(texts[((state >> 8) as usize) % texts.len()].to_owned());
        let source = set_property("body", "other", &other).apply("body").unwrap();
        let result = set_property(&source, &key, &value).apply(&source).unwrap();
        assert_eq!(get(&result), vec![other, value]);
        assert_eq!(properties(&result)[1].key, key);
        assert!(result.ends_with("---\nbody"));
    }
}

#[test]
#[ignore]
fn benchmark_properties() {
    let text =
        format!("---\n{}---\n{}", (0..200).map(|i| format!("key{i}: {i}\n")).collect::<String>(), "x".repeat(300_000));
    let start = std::time::Instant::now();
    assert_eq!(properties(&text).len(), 200);
    eprintln!("{:?}", start.elapsed());
}

#[test]
fn invalid_typed_values_and_special_keys_are_written_readably() {
    for (key, input, expected) in [
        ("tags", V::Text("a, b".into()), V::List(vec!["a, b".into()])),
        ("n", V::Number(f64::INFINITY), V::Text("inf".into())),
        ("d", V::Date("2023-02-29".into()), V::Text("2023-02-29".into())),
    ] {
        let result = set_property("", key, &input).apply("").unwrap();
        assert_eq!(get(&result), vec![expected]);
    }
}

#[test]
fn entry_ranges_cover_front_matter_and_insertions_keep_body() {
    let source = "---\na: x\n# comment\nb:\n  nested: y\nc:\n  - item\n---\nbody";
    let entries = properties(source);
    assert_eq!(entries.first().unwrap().range.start, 4);
    assert_eq!(entries.last().unwrap().range.end, source.rfind("---").unwrap());
    for pair in entries.windows(2) {
        assert_eq!(pair[0].range.end, pair[1].range.start);
    }
    for source in ["body", "", "---\nrule only"] {
        let result = set_property(source, "new", &V::Text("x".into())).apply(source).unwrap();
        assert_eq!(result, format!("---\nnew: x\n---\n{source}"));
    }
    assert_eq!(remove_property(source, "missing"), None);
}

#[test]
fn quoted_values_stay_text_and_complex_values_keep_their_source() {
    assert_eq!(
        get("---\na: \"2024-01-02\"\nb: \"true\"\nc: \"12\"\nd: {x: 1}\ne: |\n  body\n---\n"),
        vec![
            V::Text("2024-01-02".into()),
            V::Text("true".into()),
            V::Text("12".into()),
            V::Other(" {x: 1}".into()),
            V::Other(" |\n  body\n".into())
        ]
    );
}

#[test]
fn nested_flow_items_remain_other_and_quoted_items_remain_lists() {
    for value in ["[{a: 1}, {b: 2}]", "[[a, b], c]", "[[Link]]"] {
        let source = format!("---\nkey: {value}\n---\n");
        assert_eq!(get(&source), vec![V::Other(format!(" {value}"))]);
    }
    for item in ["[[Link]]", "{x}"] {
        let source = format!("---\nkey: [\"{item}\"]\n---\n");
        assert_eq!(get(&source), vec![V::List(vec![item.to_owned()])]);
    }
}

#[test]
fn editing_another_property_leaves_nested_flow_source_untouched() {
    let source = "---\nkey: [{a: 1}, {b: 2}] # keep\nother: old\n---\nbody";
    let changed = set_property(source, "other", &V::Text("new".into())).apply(source).unwrap();
    assert_eq!(changed, source.replace("other: old", "other: new"));
}
