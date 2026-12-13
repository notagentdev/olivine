use super::*;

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
