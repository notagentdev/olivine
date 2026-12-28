use super::*;
use serde_json::json;

#[test]
fn colors_accept_six_or_eight_hex_digits_and_preserve_alpha() {
    assert_eq!(color("#aaBBcc"), Some(gpui::rgb(0xaabbcc).into()));
    assert_eq!(color("#AaBBcc80"), Some(gpui::rgba(0xaabbcc80).into()));
    for bad in ["123456", "#fff", "#fffffff", "#000000000", "#猫猫", "#zzz000"] {
        assert!(color(bad).is_none());
    }
}

#[test]
fn independently_cleared_layout_does_not_fall_back_to_shared() {
    let mut config = Config::default();
    config.fixed.layout = Some(vec![]);
    assert_eq!(config.layout(&config.fixed), config.layout);
    config.independent = true;
    assert!(config.layout(&config.fixed).is_empty());
    assert_eq!(config.layout(&config.top), config.layout);
}

#[test]
fn a_bad_button_or_unknown_style_in_a_disabled_bar_still_blocks_import() {
    for (key, value) in [
        ("style", json!("Giant")),
        ("layout", json!([{"id":"unknown","icon":"bad"}])),
        ("size", json!(11)),
        ("columns", json!(33)),
    ] {
        let mut data = json!(Config::default());
        data["fixed"][key] = value;
        assert!(Config::parse(data).is_none(), "{key}");
    }
}

#[test]
fn custom_commands_require_a_unique_token_name_and_known_icon() {
    let mut r = Recipe::default();
    r.button.id = "custom:名".into();
    r.button.name = "Test".into();
    assert!(r.valid());
    for (key, value) in
        [("id", "custom:"), ("id", "custom:a b"), ("id", "editor:fake"), ("name", " \t"), ("icon", "unknown")]
    {
        let mut data = json!(r);
        data["button"][key] = json!(value);
        assert!(!serde_json::from_value::<Recipe>(data).unwrap().valid(), "{value}");
    }
}

#[test]
fn a_regex_command_must_compile_both_pattern_and_condition() {
    let mut r = Recipe::default();
    r.button.id = "custom:match".into();
    r.button.name = "Match".into();
    r.regex = true;
    for (pattern, condition, valid) in [("", "", false), ("[", "", false), (".*", "[", false), ("猫+", "^A", true)] {
        r.before = pattern.into();
        r.condition = condition.into();
        assert_eq!(r.valid(), valid);
    }
}

#[test]
fn imported_layout_rejects_missing_or_ambiguous_commands() {
    let mut recipe = Recipe::default();
    recipe.button.id = "custom:quote".into();
    recipe.button.name = "引用".into();
    let config = Config { layout: vec![recipe.button.clone()], custom: vec![recipe.clone()], ..Default::default() };
    let valid = json!(config);
    assert_eq!(json!(Config::parse(valid.clone()).unwrap()), valid);
    for commands in [json!([]), json!([recipe, recipe])] {
        let mut data = valid.clone();
        data["custom"] = commands;
        assert!(Config::parse(data).is_none());
    }
}

#[test]
fn the_built_in_prompts_keep_the_first_one_and_example_every_placeholder() {
    let templates = Ai::default().templates;
    assert_eq!(templates.first().map(|t| t.name.as_str()), Some("Copy edit"), "the first prompt stays first");
    let names: Vec<&str> = templates.iter().map(|t| t.name.as_str()).collect();
    for wanted in
        ["Copy edit", "Notes", "Explain", "Key points", "Tasks", "Dataview", "Templater", "Mermaid", "YAML", "Callouts"]
    {
        assert!(names.contains(&wanted), "{wanted} is missing from {names:?}");
    }
    let prompts: Vec<&str> = templates.iter().map(|t| t.prompt.as_str()).collect();
    let all = prompts.join("\n");
    for placeholder in ["{{selection}}", "{{note}}", "{{title}}", "{{date}}"] {
        assert!(all.contains(placeholder), "no example shows {placeholder}");
    }
    assert!(prompts.iter().all(|prompt| !prompt.trim().is_empty()), "an example has no prompt");
}

#[test]
fn saved_prompts_come_back_exactly_as_they_were_saved() {
    // A user keeps their own list: no built-in prompt is added, dropped or moved.
    let config = Config {
        ai: Ai { templates: vec![Template::new("Mine", "Sum up {{selection}} for {{title}}.")], ..Ai::default() },
        ..Config::default()
    };
    let saved = json!(config);
    let loaded = Config::parse(saved.clone()).expect("the settings load again");
    assert_eq!(json!(loaded), saved);
    assert_eq!(loaded.ai.templates, config.ai.templates, "the saved prompts are not rewritten from the defaults");
}

#[test]
fn invalid_colours_or_dimensions_reject_the_entire_import() {
    for (key, value) in
        [("fill", json!("#123")), ("ink", json!("#FFFFFFGG")), ("size", json!(33)), ("columns", json!(0))]
    {
        let mut data = json!(Config::default());
        data["following"][key] = value;
        assert!(Config::parse(data).is_none(), "{key}");
    }
}
