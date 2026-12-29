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
    assert_eq!(
        templates.iter().find(|t| t.name == "Tasks").unwrap().prompt,
        "Turn {{selection}} into Markdown checkboxes. Keep stated deadlines. Use `📅 {{date}}` for tasks due today."
    );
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
fn old_settings_without_routing_keep_the_disabled_assistant_and_add_no_credentials() {
    let mut data = json!(Config::default());
    let ai = data["ai"].as_object_mut().unwrap();
    assert!(ai.remove("routing").is_some());

    let loaded = Config::parse(data.clone()).expect("pre-routing settings remain valid");
    assert!(!loaded.ai.enabled);
    assert!(!loaded.ai.consent);
    assert!(loaded.ai.endpoint.is_empty());
    assert!(loaded.ai.model.is_empty());
    assert_eq!(loaded.ai.routing, super::ai::routing::Preference::default());

    let ai = data["ai"].as_object().unwrap();
    for forbidden in ["key", "api_key", "token", "secret", "credential"] {
        assert!(!ai.contains_key(forbidden), "old settings unexpectedly contain {forbidden}");
    }
}

#[test]
fn rewrite_settings_are_opt_in_and_default_to_one_character() {
    let ai = Ai::default();
    assert!(!ai.rewrite_enabled);
    assert_eq!(ai.rewrite_min_length, 1);
}

#[test]
fn old_settings_without_rewrite_settings_keep_their_routing_and_remain_valid() {
    let mut data = json!(Config::default());
    let ai = data["ai"].as_object_mut().unwrap();
    assert!(ai.remove("rewrite_enabled").is_some());
    assert!(ai.remove("rewrite_min_length").is_some());
    let routing = ai["routing"].clone();

    let loaded = Config::parse(data).expect("pre-rewrite settings remain valid");
    assert!(!loaded.ai.rewrite_enabled);
    assert_eq!(loaded.ai.rewrite_min_length, 1);
    assert_eq!(json!(loaded.ai.routing), routing);
}

#[test]
fn rewrite_minimum_must_be_at_least_one_character() {
    let mut data = json!(Config::default());
    data["ai"]["rewrite_min_length"] = json!(0);
    assert!(Config::parse(data).is_none());
}

#[test]
fn importing_old_settings_preserves_disabled_state_and_consent() {
    let mut data = json!(Config::default());
    let ai = data["ai"].as_object_mut().unwrap();
    ai.insert("enabled".to_owned(), json!(false));
    ai.insert("consent".to_owned(), json!(true));
    assert!(ai.remove("routing").is_some());

    let loaded = Config::parse(data.clone()).expect("pre-routing settings remain valid");
    assert!(!loaded.ai.enabled);
    assert!(loaded.ai.consent);
    assert_eq!(loaded.ai.routing, super::ai::routing::Preference::default());
}

#[test]
fn prior_layout_without_new_ai_fields_imports_unchanged() {
    let mut data = json!(Config::default());
    let old_layout = data["layout"].clone();
    let ai = data["ai"].as_object_mut().unwrap();
    ai.remove("routing");
    ai.remove("rewrite_enabled");
    ai.remove("rewrite_min_length");
    let loaded = Config::parse(data).unwrap();
    assert_eq!(json!(loaded.layout), old_layout);
    assert!(!loaded.ai.on());
    assert_eq!(loaded.ai.routing.model_for_command("ai:improve", "fallback"), "fallback");
}

#[test]
fn routing_import_rejects_malformed_or_credential_fields() {
    for (field, value) in [
        ("fast_model", json!(123)),
        ("reasoning_model", json!(["model"])),
        ("api_key", json!("secret")),
        ("endpoint", json!("https://example.com")),
    ] {
        let mut data = json!(Config::default());
        data["ai"]["enabled"] = json!(true);
        data["ai"]["consent"] = json!(true);
        data["ai"]["routing"][field] = value;
        assert!(Config::parse(data).is_none(), "{field}");
    }
}

#[test]
fn route_validation_matches_the_provider_and_blank_routes_fall_back() {
    let mut data = json!(Config::default());
    data["ai"]["format"] = json!("Gemini");
    data["ai"]["routing"]["fast_model"] = json!(" gemini-2.0-flash ");
    data["ai"]["routing"]["reasoning_model"] = json!("  ");
    let loaded = Config::parse(data.clone()).unwrap();
    assert_eq!(loaded.ai.routing.model_for_command("ai:improve", "fallback").trim(), "gemini-2.0-flash");
    assert_eq!(loaded.ai.routing.model_for_command("ai:explain", "fallback"), "fallback");
    let exported = json!(loaded);
    assert_eq!(exported["ai"]["routing"].as_object().unwrap().len(), 2);

    data["ai"]["routing"]["fast_model"] = json!("bad/model");
    assert!(Config::parse(data.clone()).is_none());
    for format in ["OpenAI", "Ollama"] {
        data["ai"]["format"] = json!(format);
        assert!(Config::parse(data.clone()).is_some(), "{format} supports model paths");
    }
}

#[test]
fn imported_models_match_discovery_validation() {
    for (format, valid, invalid) in [
        ("OpenAI", " org/model+variant ", "org/ model"),
        ("Ollama", " local/model:latest ", "local/../model"),
        ("Gemini", " gemini-2.0-flash ", "models/gemini-2.0-flash"),
    ] {
        for field in ["model", "fast_model", "reasoning_model"] {
            let mut data = json!(Config::default());
            data["ai"]["format"] = json!(format);
            let target = if field == "model" { &mut data["ai"][field] } else { &mut data["ai"]["routing"][field] };
            *target = json!(valid);
            assert!(Config::parse(data.clone()).is_some(), "{format} {field} valid");
            let target = if field == "model" { &mut data["ai"][field] } else { &mut data["ai"]["routing"][field] };
            *target = json!(invalid);
            assert!(Config::parse(data).is_none(), "{format} {field} invalid");
        }
    }
}

#[test]
fn omitted_and_blank_models_remain_valid() {
    let mut data = json!(Config::default());
    let ai = data["ai"].as_object_mut().unwrap();
    ai.remove("model");
    ai.remove("routing");
    assert!(Config::parse(data).is_some());
    let mut data = json!(Config::default());
    data["ai"]["model"] = json!(" ");
    data["ai"]["routing"]["fast_model"] = json!("");
    assert!(Config::parse(data).is_some());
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
