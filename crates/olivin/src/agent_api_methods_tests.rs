use super::*;

#[gpui::test]
fn recursive_folder_listing_excludes_siblings_with_a_shared_prefix(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("A/sub/one.md", ""), ("AB/two.md", "")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let args = params(&[("folder", json!("A")), ("recursive", json!(true)), ("ext", json!("md"))]);
    assert_eq!(
        call_host(cx, &ws, &full_profile(), "files.list", args).unwrap(),
        json!([{"path":"A/sub/one.md", "kind":"note"}])
    );
}

#[gpui::test]
fn moving_a_folder_checks_each_destination_before_moving_any_file(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work/a.md", "one"), ("Work/b.md", "two")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    for (rule, message) in [
        ("files.move(Archive/b.md)", "a deny rule of the profile refuses files.move"),
        ("files.*(Archive/b.md)", "a file is not open to this profile"),
    ] {
        let profile = Profile { deny: vec![rule.into()], ..full_profile() };
        let args = params(&[("from", json!("Work")), ("to", json!("Archive"))]);
        let error = call_host(cx, &ws, &profile, "files.move", args).unwrap_err();
        assert_eq!(error.code, ErrorCode::PermissionDenied);
        assert_eq!(error.message, message);
        assert!(!fixture.root.join("Archive").exists());
        assert_eq!(disk(&fixture, "Work/a.md"), "one");
    }
}

#[gpui::test]
fn invalid_target_names_do_not_change_the_vault(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    for (method, args) in [
        ("files.move", params(&[("from", json!("a.md")), ("to", json!("bad#name.md"))])),
        ("folders.create", params(&[("path", json!(" spaced"))])),
    ] {
        let error = call_host(cx, &ws, &full_profile(), method, args).unwrap_err();
        assert_eq!(error.code, ErrorCode::Failed);
        assert!(error.message.starts_with("invalid"));
    }
    assert_eq!(disk(&fixture, "a.md"), "one");
    assert!(!fixture.root.join(" spaced").exists());
}

#[gpui::test]
fn negative_search_limits_are_invalid(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "needle")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let args = params(&[("query", json!("needle")), ("limit", json!(-1))]);
    assert_eq!(call_host(cx, &ws, &full_profile(), "search.query", args).unwrap_err().code, ErrorCode::InvalidParams);
}

#[gpui::test]
fn host_methods_reject_each_missing_required_argument(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let profile = full_profile();
    for def in methods() {
        if matches!(def.name, "app.methods" | "app.access" | "events.subscribe") {
            continue;
        }
        for missing in def.params.iter().filter(|param| param.required) {
            let args = def
                .params
                .iter()
                .filter(|p| p.required && p.name != missing.name)
                .map(|p| (p.name.to_owned(), json!("a.md")))
                .collect();
            let error = call_host(cx, &ws, &profile, def.name, args).unwrap_err();
            assert_eq!(error.code, ErrorCode::InvalidParams, "{} without {}", def.name, missing.name);
        }
    }
}

#[gpui::test]
fn patch_rejects_an_empty_search_without_mutating_the_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "😀")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let args =
        params(&[("path", json!("a.md")), ("old", json!("")), ("new", json!("replacement")), ("all", json!(true))]);
    let error = call_host(cx, &ws, &full_profile(), "files.patch", args).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidParams);
    assert_eq!(disk(&fixture, "a.md"), "😀");
}

#[gpui::test]
fn moving_a_folder_into_itself_leaves_its_notes_in_place(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("A/one.md", "note")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let args = params(&[("from", json!("A")), ("to", json!("A/nested"))]);
    let error = call_host(cx, &ws, &full_profile(), "files.move", args).unwrap_err();
    assert_eq!(error.code, ErrorCode::Failed);
    assert_eq!(disk(&fixture, "A/one.md"), "note");
}

#[gpui::test]
fn appending_to_an_empty_file_does_not_insert_a_leading_newline(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let args = params(&[("path", json!("a.md")), ("text", json!("一\r\n"))]);
    call_host(cx, &ws, &full_profile(), "files.append", args).unwrap();
    assert_eq!(disk(&fixture, "a.md"), "一\r\n");
}

#[gpui::test]
fn every_host_method_rejects_unknown_arguments(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let profile = full_profile();
    for def in methods() {
        if matches!(def.name, "app.methods" | "app.access" | "events.subscribe") {
            continue;
        }
        let error = call_host(cx, &ws, &profile, def.name, params(&[("unexpected", json!(true))])).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidParams, "{}", def.name);
    }
}

#[gpui::test]
fn missing_property_patch_and_base_targets_are_not_created(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let profile = full_profile();
    for (method, args) in [
        ("properties.read", json!({})),
        ("properties.set", json!({"name":"x", "value":true})),
        ("properties.remove", json!({"name":"x"})),
        ("files.patch", json!({"old":"a","new":"b"})),
        ("bases.views", json!({})),
        ("bases.query", json!({})),
    ] {
        let name = if method.starts_with("bases.") { "無.base" } else { "無.md" };
        let mut args = args.as_object().unwrap().clone();
        args.insert("path".into(), json!(name));
        let error = call_host(cx, &ws, &profile, method, args).unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound, "{method}");
        assert!(!fixture.root.join(name).exists());
    }
}

#[gpui::test]
fn patch_all_replaces_only_the_requested_unicode_text(cx: &mut TestAppContext) {
    let name = "Ä. 章.md";
    let fixture = Fixture::new(&[(name, "🙂章\r\n章🙂")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let args = params(&[("path", json!(name)), ("old", json!("章")), ("new", json!("ü")), ("all", json!(true))]);
    call_host(cx, &ws, &full_profile(), "files.patch", args).unwrap();
    assert_eq!(disk(&fixture, name), "🙂ü\r\nü🙂");
}

#[gpui::test]
fn a_slow_expression_is_searched_to_its_end(cx: &mut TestAppContext) {
    let slow = format!("{}b\n", "a".repeat(1990));
    let names: Vec<String> = (0..60).map(|i| format!("n{i:02}.md")).collect();
    let mut notes: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), slow.as_str())).collect();
    notes.push(("z.md", "harbor"));
    let fixture = Fixture::new(&notes);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let args = params(&[("query", json!(r"/((a+)\2?)+$|harbor/"))]);
    let found = call_host(cx, &ws, &full_profile(), "search.query", args).unwrap();
    assert_eq!(found.as_array().map(Vec::len), Some(1));
    assert_eq!(found.pointer("/0/path"), Some(&json!("z.md")));
}

#[gpui::test]
fn a_search_gives_as_many_notes_as_asked_for(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..600).map(|i| format!("n{i:03}.md")).collect();
    let notes: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), "harbor")).collect();
    let fixture = Fixture::new(&notes);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let args = params(&[("query", json!("harbor")), ("limit", json!(1000))]);
    let found = call_host(cx, &ws, &full_profile(), "search.query", args).unwrap();
    assert_eq!(found.as_array().map(Vec::len), Some(600));
}
