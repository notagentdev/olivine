use serde_json::{Value, json};

use super::*;

const URL: &str = "https://example.com/";

fn entry(selector: &str, role: &str, name: &str, level: u64) -> Value {
    json!({ "selector": selector, "role": role, "name": name, "level": level })
}

fn page(url: &str, entries: Vec<Value>, more: bool) -> Value {
    json!({
        "url": url,
        "ok": true,
        "error": null,
        "value": { "title": "Example", "loading": false, "text": "", "entries": entries, "more": more },
    })
}

fn target(text: &str) -> RefEntry {
    RefEntry { url: text.to_owned(), selector: text.to_owned(), role: text.to_owned(), name: text.to_owned() }
}

#[test]
fn hostile_text_stays_inside_its_json_string() {
    let hostile = "'\"`; alert(1); ${x} </script>\\ \u{2028}";
    let escaped = js_string(hostile);
    let values = [hostile.to_owned(), "plain".to_owned()];
    let scripts = [
        snapshot_script(hostile, true, 0),
        click_script(&target(hostile), true),
        fill_script(&target(hostile), hostile),
        press_script(&target(hostile), hostile),
        select_script(&target(hostile), &values),
        scroll_script(hostile, None, 1, 2),
        scroll_script(hostile, Some(&target(hostile)), 0, 0),
        wait_script(hostile, Some(hostile)),
        get_script(&target(hostile), "attribute", Some(hostile)).unwrap(),
    ];
    for script in scripts {
        assert!(script.contains(&escaped), "{script}");
        assert!(!script.replace(&escaped, "").contains("alert(1)"), "{script}");
        assert!(script.starts_with("(() => {\n  const url = location.href;\n  if (url !== "));
    }
}

#[test]
fn refs_count_up_and_belong_to_their_address() {
    let mut refs = RefMap::default();
    let first = snapshot_result(&page(URL, vec![entry("#a", "button", "A", 0)], false), 0, &mut refs).unwrap();
    assert_eq!(first["text"], "- button \"A\" [ref=e1]");
    let other = "https://other.example/";
    let second = snapshot_result(
        &page(other, vec![entry("#a", "button", "A", 0), entry("#b", "link", "", 1)], false),
        0,
        &mut refs,
    )
    .unwrap();
    assert_eq!(second["text"], "- button \"A\" [ref=e2]\n  - link [ref=e3]");
    assert_eq!(refs.resolve("e1", URL).map(|e| e.selector.as_str()), Some("#a"));
    assert!(refs.resolve("e1", other).is_none());
    assert!(refs.resolve("e2", URL).is_none());
    assert_eq!(refs.resolve("e3", other).map(|e| e.role.as_str()), Some("link"));
    assert!(refs.resolve("e4", other).is_none());
    assert!(refs.resolve("@e3", other).is_none());
}

#[test]
fn outline_has_levels_quotes_and_limits() {
    let mut refs = RefMap::default();
    let result = snapshot_result(
        &page(
            URL,
            vec![
                entry("nav", "navigation", "Main", 0),
                entry("nav > a", "link", "Say \"hi\"", 1),
                entry("", "button", "no selector", 0),
                entry("#x", "", "no role", 0),
            ],
            true,
        ),
        0,
        &mut refs,
    )
    .unwrap();
    assert_eq!(
        result,
        json!({
            "url": URL,
            "title": "Example",
            "loading": false,
            "text": "- navigation \"Main\" [ref=e1]\n  - link \"Say 'hi'\" [ref=e2]",
            "cut": true,
            "next": 4,
        })
    );

    let name = "n".repeat(120);
    let many = (0..MAX_ELEMENTS).map(|i| entry(&format!("#e{i}"), "button", &name, 0)).collect();
    let result = snapshot_result(&page(URL, many, false), 0, &mut refs).unwrap();
    let text = result["text"].as_str().unwrap();
    assert!(text.chars().count() <= MAX_CHARS);
    let first = text.lines().count();
    assert!(first < MAX_ELEMENTS);
    assert_eq!((&result["cut"], &result["next"]), (&json!(true), &json!(first)));

    // The next answer goes on where this one ends, until every element was told.
    let rest = (first..MAX_ELEMENTS).map(|i| entry(&format!("#e{i}"), "button", &name, 0)).collect();
    let result = snapshot_result(&page(URL, rest, false), first, &mut refs).unwrap();
    assert_eq!(result["text"].as_str().unwrap().lines().count(), MAX_ELEMENTS - first);
    assert_eq!((&result["cut"], &result["next"]), (&json!(false), &json!(null)));
    // The name of a button is never cut, only the name of a part of the page.
    assert_eq!(snapshot_script(URL, false, 0).matches("slice(0, 120)").count(), 1);
    assert!(snapshot_script(URL, false, 0).contains("parts.has(role) && text.length > 120"));
    assert!(snapshot_script(URL, false, first).contains(&format!("if (seen >= {first})")));

    let mut empty = page(URL, Vec::new(), false);
    empty["value"]["text"] = json!("Only text here");
    let result = snapshot_result(&empty, 0, &mut refs).unwrap();
    assert_eq!(result["text"], "Only text here");
    assert_eq!(result["cut"], false);
}

#[test]
fn an_answer_that_is_no_answer_fails() {
    let failed = Err(Refusal::Failed("the page gave no answer".to_owned()));
    for value in [json!(null), json!("text"), json!({ "ok": true }), json!({ "url": URL }), json!([1])] {
        assert_eq!(answer(&value), failed, "{value}");
        assert_eq!(snapshot_result(&value, 0, &mut RefMap::default()), failed);
    }
    let refused = |error: &str| json!({ "url": "https://moved.example/", "ok": false, "error": error, "value": null });
    assert_eq!(answer(&refused("conflict")), Err(Refusal::Conflict("https://moved.example/".to_owned())));
    assert!(matches!(answer(&refused("not_found")), Err(Refusal::NotFound(m)) if m.contains("take a new snapshot")));
    assert!(matches!(answer(&refused("no_option")), Err(Refusal::NotFound(m)) if m.contains("nothing was chosen")));
    assert_eq!(answer(&refused("boom")), Err(Refusal::Failed("boom".to_owned())));
    assert_eq!(answer(&json!({ "url": URL, "ok": true, "value": 3 })), Ok(json!(3)));
    assert_eq!(answer(&json!({ "url": URL, "ok": true })), Ok(Value::Null));
}

#[test]
fn getters_take_known_words_only() {
    let target = target("#a");
    for what in ["text", "value", "visible", "enabled", "checked"] {
        assert!(get_script(&target, what, None).is_some(), "{what}");
    }
    assert!(get_script(&target, "attribute", None).is_none());
    assert!(get_script(&target, "html", None).is_none());
    let value = get_script(&target, "value", None).unwrap();
    assert!(value.contains("'password'"));
    assert!(get_script(&target, "attribute", Some("value")).unwrap().contains("'password'"));
}
