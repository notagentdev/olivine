use super::*;
use olivin_ui::IconName;
use serde_json::json;

#[test]
fn toolbar_config_round_trips_and_rejects_bad_fields_and_nested_menus() {
    let config = Config::default();
    assert!(config.enabled && config.top.enabled && !config.fixed.enabled && !config.following.enabled);
    assert_eq!(Config::parse(json!(config)).as_ref(), Some(&config));
    for (key, value) in [("columns", 0), ("size", 33)] {
        let mut bad = json!(config);
        bad["following"][key] = json!(value);
        assert_eq!(Config::parse(bad), None);
    }
    let menu = Button::menu("Inner", IconName::Edit, vec![]);
    let mut bad = config;
    bad.layout.push(Button::menu("Outer", IconName::Edit, vec![menu]));
    assert_eq!(Config::parse(json!(bad)), None);
}

#[test]
fn toolbar_regex_preview_respects_condition_captures_flags_and_scope() {
    let mut r = Recipe {
        regex: true,
        before: "^(foo)".into(),
        after: "<$1>".into(),
        condition: "ok".into(),
        insensitive: true,
        multiline: true,
        ..Default::default()
    };
    assert_eq!(r.preview("foo"), None);
    assert_eq!(r.preview("FOO\nfoo ok").as_deref(), Some("<FOO>\n<foo> ok"));
    r.global = false;
    assert_eq!(r.preview("FOO\nfoo ok").as_deref(), Some("<FOO>\nfoo ok"));
    r.before = "[".into();
    assert_eq!(r.preview("ok"), None);
}
