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
fn upload_script_checks_file_input_and_dispatches_events() {
    let script = upload_script(&target(URL), "name\".txt", &[0, 1, 255]);
    assert!(script.contains("HTMLInputElement"));
    assert!(script.contains("DataTransfer"));
    assert!(script.contains("new realm.File"));
    assert!(script.contains("[0,1,255]"));
    assert!(script.contains(&js_string("name\".txt")));
    assert!(script.contains("'input'"));
    assert!(script.contains("'change'"));
    assert!(script.starts_with("(() => {\n  const url = location.href;\n  if (url !== "));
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

/// The ref of an element inside a shadow root of the page and inside a frame of that shadow root.
fn nested(selector: &str) -> RefEntry {
    let chain = vec![
        json!({ "kind": "shadow", "host": "#editor" }),
        json!({ "kind": "frame", "host": "iframe:nth-of-type(1)", "address": "about:srcdoc" }),
    ];
    let way = json!({ "chain": chain, "selector": selector });
    RefEntry {
        url: URL.to_owned(),
        selector: format!("{CONTEXT}{way}"),
        role: "button".to_owned(),
        name: "Save".to_owned(),
    }
}

#[test]
fn a_ref_inside_a_shadow_root_or_a_frame_walks_its_way_to_it() {
    let nested = nested("#save");
    let script = click_script(&nested, false);
    let encoded = nested.selector.strip_prefix(CONTEXT).unwrap_or_default();
    assert!(script.contains(&format!("const el = inContext({});", js_string(encoded))), "{script}");
    assert!(!script.contains("document.querySelector(\"@context:"), "{script}");
    // The role and the name of the snapshot are checked again, as for a plain element.
    assert!(script.contains("roleOf(el) !== \"button\""), "{script}");
    assert!(script.contains("nameOf(el, \"button\") !== \"Save\""), "{script}");
    // A plain ref still leads straight to its element.
    let plain = click_script(&target("#save"), false);
    assert!(plain.contains("const el = document.querySelector(\"#save\");"), "{plain}");
    assert!(!plain.contains("inContext("), "{plain}");
    // A ref of no known kind is no ref, and the script says so instead of guessing.
    let odd = RefEntry {
        selector: format!("{CONTEXT}{{\"chain\":[{{\"host\":\"#a\"}}],\"selector\":\"#b\"}}"),
        ..nested.clone()
    };
    assert!(click_script(&odd, false).contains("inContext("));
}

#[test]
fn a_frame_is_entered_only_at_the_address_of_the_grant() {
    // A frame of the page, at its address or inheriting it, and nothing else.
    assert!(HELPERS.contains("if (!['iframe', 'frame'].includes(host.localName)) return null;"), "{HELPERS}");
    assert!(
        HELPERS.contains("return href === url || href === 'about:srcdoc' || href === 'about:blank' ? doc : null;"),
        "{HELPERS}"
    );
    assert!(HELPERS.contains("try { doc = host.contentDocument; } catch (e) { return null; }"), "{HELPERS}");
    // The page is the one the grant names, so every other address is another page.
    assert!(!HELPERS.contains("startsWith("), "{HELPERS}");
    assert!(!HELPERS.contains("location.origin"), "{HELPERS}");
    let snapshot = snapshot_script(URL, true, 0);
    assert!(snapshot.contains("const frame = childFrame(el);"), "{snapshot}");
    assert!(snapshot.contains("{ kind: 'frame', address: frame.location.href, host }"), "{snapshot}");
    // A frame that is not shown on the page is not read.
    assert!(snapshot.contains("} else if (visible(el)) {"), "{snapshot}");
}

#[test]
fn a_context_ref_is_checked_again_at_every_step() {
    // The way is parsed with a guard, so a ref that is not ours finds nothing instead of throwing.
    assert!(HELPERS.contains("try { parsed = JSON.parse(encoded); } catch (e) { return null; }"), "{HELPERS}");
    assert!(HELPERS.contains("!Array.isArray(parsed.chain)"), "{HELPERS}");
    assert!(HELPERS.contains("typeof parsed.selector !== 'string'"), "{HELPERS}");
    assert!(HELPERS.contains("if (!step || typeof step.host !== 'string') return null;"), "{HELPERS}");
    // Every step is resolved again, in its own root: a shadow root that is gone, or a frame at another
    // address or no longer shown, ends the walk.
    assert!(HELPERS.contains("const el = root.querySelector(step.host);"), "{HELPERS}");
    assert!(HELPERS.contains("root = el.shadowRoot;"), "{HELPERS}");
    assert!(
        HELPERS.contains("if (!root || root.location.href !== step.address || !visible(el)) return null;"),
        "{HELPERS}"
    );
    assert!(HELPERS.contains("} else return null;"), "{HELPERS}");
    // The bound of a walk is checked on both sides: when the snapshot makes one and when an action walks it.
    assert!(HELPERS.contains("parsed.chain.length > MAX_CONTEXT"), "{HELPERS}");
    let snapshot = snapshot_script(URL, false, 0);
    assert!(snapshot.contains("if (chain.length === MAX_CONTEXT) continue;"), "{snapshot}");
}

#[test]
fn the_limit_of_a_context_is_the_one_we_say() {
    assert!(HELPERS.contains(&format!("const MAX_CONTEXT = {MAX_CONTEXT};")), "{HELPERS}");
    assert_eq!(CONTEXT, "@context:");
}

#[test]
fn an_action_in_a_frame_uses_that_frame() {
    // Events and interfaces come from the window of the element, never from the window of the page:
    // a frame has its own constructors and its own event loop objects.
    let targets = [nested("#save"), target("#save")];
    for target in &targets {
        let click = click_script(target, false);
        assert!(click.contains("const realm = el.ownerDocument.defaultView;"), "{click}");
        assert!(click.contains("if (!realm) return fail('the element is in no window');"), "{click}");
        assert!(click.contains("new realm.MouseEvent('mousedown'"), "{click}");
        assert!(click.contains("view: realm"), "{click}");
        let fill = fill_script(target, "text");
        assert!(fill.contains("el instanceof realm.HTMLTextAreaElement"), "{fill}");
        assert!(fill.contains("new realm.InputEvent('input'"), "{fill}");
        let press = press_script(target, "Enter");
        assert!(press.contains("new realm.KeyboardEvent('keydown'"), "{press}");
        let select = select_script(target, &["a".to_owned()]);
        assert!(select.contains("el instanceof realm.HTMLSelectElement"), "{select}");
        assert!(select.contains("new realm.Event('change'"), "{select}");
        let get = get_script(target, "value", None).unwrap();
        assert!(get.contains("el instanceof realm.HTMLInputElement"), "{get}");
    }
}

#[test]
fn the_snapshot_reads_open_shadow_roots_and_their_frames() {
    let snapshot = snapshot_script(URL, true, 0);
    // The way of an element inside a shadow root or a frame is carried by its ref, and a plain
    // element of the page keeps its plain selector.
    assert!(
        snapshot
            .contains("const where = chain.length ? \"@context:\" + JSON.stringify({ chain, selector }) : selector;"),
        "{snapshot}"
    );
    // A selector of a shadow root is looked up in that root, not in the page.
    assert!(snapshot.contains("el.getRootNode().querySelector(s) === el"), "{snapshot}");
    assert!(snapshot.contains("const parent = cur.parentNode;"), "{snapshot}");
    // The walk is a stack, so a deep page cannot run it out of stack, and shadow children and the
    // body of a frame join it.
    assert!(snapshot.contains("const pending = document.body ? [[document.body, 0, []]] : [];"), "{snapshot}");
    assert!(snapshot.contains("while (pending.length && !more) {"), "{snapshot}");
    assert!(snapshot.contains("for (const child of Array.from(shadow.children).reverse())"), "{snapshot}");
    assert!(snapshot.contains("{ kind: 'shadow', host }"), "{snapshot}");
    assert!(snapshot.contains("pending.push([frame.body, next, way]);"), "{snapshot}");
    assert!(!snapshot.contains("walk(child"), "{snapshot}");
    // The text of a page that has no elements is the text of the documents of that page only.
    assert!(snapshot.contains("documents.push(frame);"), "{snapshot}");
    assert!(snapshot.contains("const text = seen ? '' : norm(documents.map((doc)"), "{snapshot}");
}
