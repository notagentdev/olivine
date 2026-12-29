use super::*;

pub(super) fn toolbar_input(cx: &mut VisualTestContext, key: &str, value: &str) {
    toolbar_click(cx, key);
    press(cx, "secondary-a");
    cx.simulate_input(value);
    repaint(cx);
}

pub(super) fn toolbar_clear(cx: &mut VisualTestContext, key: &str) {
    toolbar_click(cx, key);
    press(cx, "secondary-a");
    press(cx, "backspace");
}

#[gpui::test]
fn pkmer_buttons_do_not_change_service_settings(cx: &mut TestAppContext) {
    let (setup, cx) = setup_from(cx, &[], &[], Some(json!({"editing_toolbar":{"ai":{"enabled":false}}})));
    let view = open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    toolbar_click(cx, "AI");
    let before = saved(&setup)["editing_toolbar"]["ai"].clone();
    toolbar_click(cx, "ai-pkmer-login");
    assert_eq!(view.read_with(cx, |view, _| view.pkmer_message_for_test().to_owned()), "PKMer test sign-in requested.");
    toolbar_click(cx, "ai-pkmer-logout");
    assert_eq!(view.read_with(cx, |view, _| view.pkmer_message_for_test().to_owned()), "PKMer signed out.");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"], before);
}

#[gpui::test]
fn fixed_offsets_and_following_columns_are_saved_per_position(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    for key in ["Appearance", "Fixed", "Glass", "Horizontal-+", "Vertical-+", "Following", "Columns-+", "Tiny"] {
        toolbar_click(cx, key);
    }
    let config = crate::workspace::toolbar::Config::default();
    let saved = &saved(&setup)["editing_toolbar"];
    assert_eq!(saved["fixed"]["x"], config.fixed.x + 10);
    assert_eq!(saved["fixed"]["y"], config.fixed.y + 5);
    assert_eq!(saved["fixed"]["style"], "Glass");
    assert_eq!(saved["following"]["columns"], config.following.columns + 1);
    assert_eq!(saved["following"]["style"], "Tiny");
    assert_eq!(saved["top"], json!(config.top));
}

#[gpui::test]
fn invalid_ink_prevents_a_partial_fill_change(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    toolbar_click(cx, "Appearance");
    toolbar_click(cx, "Glass");
    let before = saved(&setup);
    toolbar_input(cx, "Fill", "#11223388");
    toolbar_input(cx, "Ink", "#oops");
    toolbar_click(cx, "apply");
    assert_eq!(saved(&setup), before);
    toolbar_input(cx, "Ink", "#445566");
    toolbar_click(cx, "apply");
    let bar = &saved(&setup)["editing_toolbar"]["top"];
    assert_eq!(bar["fill"], "#11223388");
    assert_eq!(bar["ink"], "#445566");
    assert_eq!(bar["style"], "Custom");
    toolbar_click(cx, "Vibrant");
    let bar = &saved(&setup)["editing_toolbar"]["top"];
    assert_eq!(bar["fill"], "#7E57C2");
    assert_eq!(bar["ink"], "#FFFFFF");
    assert_eq!(bar["size"], 20);
}

#[gpui::test]
fn merging_a_layout_updates_matching_buttons_and_preserves_dividers(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    toolbar_click(cx, "independent");
    toolbar_click(cx, "Import / Export");
    toolbar_click(cx, "Fixed");
    let shared = saved(&setup)["editing_toolbar"]["layout"].clone();
    let mut button = shared[0].clone();
    button["name"] = json!("Undo 🐈");
    let mut divider = button.clone();
    divider["id"] = json!("divider");
    toolbar_input(cx, "JSON", &json!({"layout":[button,divider,divider]}).to_string());
    toolbar_click(cx, "merge");
    let data = &saved(&setup)["editing_toolbar"];
    assert_eq!(data["layout"], shared);
    let fixed = data["fixed"]["layout"].as_array().unwrap();
    assert_eq!(fixed[0], button);
    assert_eq!(fixed.len(), shared.as_array().unwrap().len() + 2);
}

#[gpui::test]
fn imported_settings_cannot_grant_service_consent(cx: &mut TestAppContext) {
    let mut config = crate::workspace::toolbar::Config::default();
    config.ai.enabled = true;
    config.ai.consent = false;
    config.ai.endpoint = "https://writing.example.com/v1".into();
    let imported_ai = {
        let mut ai = config.ai.clone();
        ai.consent = true;
        ai
    };
    let (setup, cx) = setup_from(cx, &[], &[], Some(json!({ "editing_toolbar": config })));
    open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    toolbar_click(cx, "Import / Export");
    toolbar_input(cx, "JSON", &json!({"ai": imported_ai}).to_string());
    toolbar_click(cx, "merge");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["consent"], false);
}

#[gpui::test]
fn export_copies_only_the_selected_sections(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    toolbar_click(cx, "independent");
    toolbar_click(cx, "Import / Export");
    let config = &saved(&setup)["editing_toolbar"];
    for (scope, keys) in [
        ("Commands", vec!["custom"]),
        ("Layout", vec!["layout"]),
        ("Layouts", vec!["layout", "top", "following", "fixed", "independent"]),
        ("All", config.as_object().unwrap().keys().map(String::as_str).collect()),
    ] {
        toolbar_click(cx, &format!("scope-{scope}"));
        toolbar_click(cx, "export");
        let text = cx.read_from_clipboard().unwrap().text().unwrap();
        let mut expected = json!({});
        for key in keys {
            expected[key] = config[key].clone();
        }
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), expected, "{scope}");
    }
}

pub(super) fn toolbar_click(cx: &mut VisualTestContext, key: &str) {
    let id = format!("settings-toolbar-{key}");
    reveal(cx, &id);
    click_on(cx, &id);
}

#[gpui::test]
fn resetting_top_appearance_preserves_visibility_and_layout_mode(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    for key in ["independent", "top", "Appearance", "hide", "center", "Size-+"] {
        toolbar_click(cx, key);
    }
    let bar = &saved(&setup)["editing_toolbar"]["top"];
    assert_eq!(bar["hide"], true);
    assert_eq!(bar["center"], true);
    assert_eq!(bar["size"], 19);
    assert_eq!(bar["style"], "Custom");
    toolbar_click(cx, "reset");
    let config = &saved(&setup)["editing_toolbar"];
    assert_eq!(config["independent"], true);
    assert_eq!(config["top"]["enabled"], false);
    assert_eq!(config["top"]["style"], "Default");
    assert_eq!(config["top"]["size"], 18);
}

#[gpui::test]
fn resetting_font_colours_leaves_custom_backgrounds_intact(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    toolbar_click(cx, "Colours");
    toolbar_click(cx, "Colour");
    cx.simulate_input("#11335588");
    repaint(cx);
    for (name, key) in [("Font", "fonts"), ("Background", "backgrounds")] {
        toolbar_click(cx, &format!("slot-{name}-0"));
        assert_eq!(saved(&setup)["editing_toolbar"][key][0], "#11335588");
    }
    let before = saved(&setup);
    toolbar_input(cx, "Colour", "invalid");
    toolbar_click(cx, "slot-Font-0");
    assert_eq!(saved(&setup), before);
    toolbar_click(cx, "reset-Font");
    assert_ne!(saved(&setup)["editing_toolbar"]["fonts"][0], "#11335588");
    assert_eq!(saved(&setup)["editing_toolbar"]["backgrounds"][0], "#11335588");
    toolbar_click(cx, "reset-Background");
    assert_ne!(saved(&setup)["editing_toolbar"]["backgrounds"][0], "#11335588");
}

#[gpui::test]
fn the_model_list_can_be_navigated_and_chosen_with_the_keyboard(cx: &mut TestAppContext) {
    let mut config = crate::workspace::toolbar::Config::default();
    config.ai.enabled = true;
    config.ai.consent = true;
    config.ai.endpoint = "https://writing.example.com/v1".into();
    config.ai.model = "small".into();
    let (setup, cx) = setup_from(cx, &[], &[], Some(json!({ "editing_toolbar": config })));
    let view = open_settings(cx, &setup);
    view.update(cx, |view, _| view.model_choices_for_test(vec!["first".into(), "next".into()]));
    section(cx, "editing-toolbar");
    toolbar_click(cx, "AI");
    toolbar_click(cx, "ai-models");
    assert!(view.read_with(cx, |view, _| view.has_model_choices_for_test()));

    let focus = view.read_with(cx, |view, _| view.model_list_focus_for_test());
    cx.update(|window, _| window.focus(&focus));
    repaint(cx);
    press(cx, "down");
    assert_eq!(
        view.read_with(cx, |view, _| view.selected_model_for_test().map(str::to_owned)).as_deref(),
        Some("next")
    );
    press(cx, "x");
    assert_eq!(
        view.read_with(cx, |view, _| view.selected_model_for_test().map(str::to_owned)).as_deref(),
        Some("next")
    );
    assert!(view.read_with(cx, |view, _| view.has_model_choices_for_test()));
    press(cx, "enter");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["model"], "next");
    assert!(!view.read_with(cx, |view, _| view.has_model_choices_for_test()));

    toolbar_click(cx, "ai-models");
    let focus = view.read_with(cx, |view, _| view.model_list_focus_for_test());
    cx.update(|window, _| window.focus(&focus));
    repaint(cx);
    toolbar_input(cx, "Endpoint", "https://other.example.com/v1");
    toolbar_input(cx, "Key", "secret");
    assert_eq!(
        view.read_with(cx, |view, app| view.toolbar_value_for_test("Endpoint", app)),
        "https://other.example.com/v1"
    );
    assert_eq!(view.read_with(cx, |view, app| view.toolbar_value_for_test("Key", app)), "secret");
    let focus = view.read_with(cx, |view, _| view.model_list_focus_for_test());
    cx.update(|window, _| window.focus(&focus));
    repaint(cx);
    press(cx, "up");
    assert_eq!(
        view.read_with(cx, |view, _| view.selected_model_for_test().map(str::to_owned)).as_deref(),
        Some("first")
    );
    press(cx, "escape");
    assert!(!view.read_with(cx, |view, _| view.has_model_choices_for_test()));
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["model"], "next");
    assert_eq!(
        view.read_with(cx, |view, app| view.toolbar_value_for_test("Endpoint", app)),
        "https://other.example.com/v1"
    );
    assert_eq!(view.read_with(cx, |view, app| view.toolbar_value_for_test("Key", app)), "secret");
}

#[gpui::test]
fn stale_model_lookup_is_discarded_after_service_or_consent_changes(cx: &mut TestAppContext) {
    let mut config = crate::workspace::toolbar::Config::default();
    config.ai.enabled = true;
    config.ai.consent = true;
    config.ai.endpoint = "https://writing.example.com/v1".into();
    let (setup, cx) = setup_from(cx, &[], &[], Some(json!({ "editing_toolbar": config })));
    let view = open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    toolbar_click(cx, "AI");

    for action in ["ai-format-Ollama", "ai-consent", "ai-enabled"] {
        let version = view.update(cx, |view, _| view.pending_model_lookup_for_test());
        toolbar_click(cx, action);
        view.update(cx, |view, _| view.finish_model_lookup_for_test(version));
        assert!(!view.read_with(cx, |view, _| view.has_model_choices_for_test()), "{action}");
        if action == "ai-format-Ollama" {
            assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["consent"], false);
            toolbar_click(cx, "ai-consent");
        } else {
            toolbar_click(cx, action);
        }
    }
    let version = view.update(cx, |view, _| view.pending_model_lookup_for_test());
    toolbar_input(cx, "Endpoint", "https://other.example.com/v1");
    toolbar_click(cx, "ai-service");
    view.update(cx, |view, _| view.finish_model_lookup_for_test(version));
    assert!(!view.read_with(cx, |view, _| view.has_model_choices_for_test()));
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["consent"], false);
}

#[gpui::test]
fn invalid_gemini_models_leave_saved_service_unchanged(cx: &mut TestAppContext) {
    let mut config = crate::workspace::toolbar::Config::default();
    config.ai.enabled = true;
    config.ai.consent = true;
    config.ai.format = "Gemini".into();
    config.ai.endpoint = "https://writing.example.com/v1".into();
    config.ai.model = "good-model".into();
    let (setup, cx) = setup_from(cx, &[], &[], Some(json!({ "editing_toolbar": config })));
    let view = open_settings(cx, &setup);
    view.update(cx, |view, _| view.model_choices_for_test(vec!["bad/model".into()]));
    section(cx, "editing-toolbar");
    toolbar_click(cx, "AI");
    let original = saved(&setup)["editing_toolbar"]["ai"].clone();

    toolbar_input(cx, "Fast model", "bad/model");
    toolbar_click(cx, "ai-service");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"], original);
    toolbar_input(cx, "Fast model", "good-fast");
    toolbar_click(cx, "ai-service");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["routing"]["fast_model"], "good-fast");

    toolbar_click(cx, "ai-model-target-reasoning");
    toolbar_click(cx, "ai-models");
    toolbar_click(cx, "ai-model-0");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["routing"]["reasoning_model"], serde_json::Value::Null);
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["routing"]["fast_model"], "good-fast");

    toolbar_click(cx, "ai-format-Ollama");
    toolbar_input(cx, "Fast model", "vendor/model");
    toolbar_click(cx, "ai-service");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["routing"]["fast_model"], "vendor/model");
    toolbar_click(cx, "ai-format-Gemini");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["format"], "Ollama");
}

#[gpui::test]
fn rewrite_preferences_are_explicit_and_preserve_other_ai_settings(cx: &mut TestAppContext) {
    let mut config = crate::workspace::toolbar::Config::default();
    config.ai.enabled = true;
    config.ai.consent = true;
    config.ai.model = "saved-model".into();
    let (setup, cx) =
        setup_from(cx, &[("a.md", "selected text")], &["a.md"], Some(json!({ "editing_toolbar": config })));
    let offline = setup.workspace.update(cx, |workspace, _| workspace.assistant_offline_for_test(vec![]));
    open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    toolbar_click(cx, "AI");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["rewrite_enabled"], false);
    toolbar_click(cx, "ai-rewrite-enabled");
    toolbar_input(cx, "Minimum selection length", "24");
    toolbar_click(cx, "ai-rewrite-min-save");
    let ai = &saved(&setup)["editing_toolbar"]["ai"];
    assert_eq!(ai["rewrite_enabled"], true);
    assert_eq!(ai["rewrite_min_length"], 24);
    assert_eq!(ai["consent"], true);
    assert_eq!(ai["model"], "saved-model");

    toolbar_input(cx, "Minimum selection length", "0");
    toolbar_click(cx, "ai-rewrite-min-save");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["rewrite_min_length"], 1);
    toolbar_input(cx, "Minimum selection length", "99999999999999999999999999999999999");
    toolbar_click(cx, "ai-rewrite-min-save");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["rewrite_min_length"], 100_000);
    toolbar_input(cx, "Minimum selection length", "invalid");
    toolbar_click(cx, "ai-rewrite-min-save");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["rewrite_min_length"], 100_000);
    toolbar_click(cx, "ai-rewrite-enabled");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["rewrite_enabled"], false);
    assert!(offline.lock().expect("the fake service").asks.is_empty());
}

#[gpui::test]
fn routing_models_can_be_configured_and_cleared_without_automatic_discovery(cx: &mut TestAppContext) {
    let mut config = crate::workspace::toolbar::Config::default();
    config.ai.enabled = true;
    config.ai.consent = true;
    config.ai.endpoint = "https://writing.example.com/v1".into();
    config.ai.model = "default".into();
    let (setup, cx) = setup_from(cx, &[], &[], Some(json!({ "editing_toolbar": config })));
    let view = open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    toolbar_click(cx, "AI");

    toolbar_input(cx, "Fast model", "fast-model");
    toolbar_input(cx, "Reasoning model", "reasoning-model");
    toolbar_click(cx, "ai-service");
    let ai = &saved(&setup)["editing_toolbar"]["ai"];
    assert_eq!(ai["routing"]["fast_model"], "fast-model");
    assert_eq!(ai["routing"]["reasoning_model"], "reasoning-model");
    assert_eq!(ai["model"], "default");

    toolbar_clear(cx, "Fast model");
    toolbar_clear(cx, "Reasoning model");
    toolbar_click(cx, "ai-service");
    let ai = &saved(&setup)["editing_toolbar"]["ai"];
    assert!(ai["routing"]["fast_model"].is_null());
    assert!(ai["routing"]["reasoning_model"].is_null());
    assert_eq!(ai["model"], "default");
    assert!(!view.read_with(cx, |view, _| view.has_model_choices_for_test()));
}

#[gpui::test]
fn keyboard_model_selection_can_fill_a_routing_slot(cx: &mut TestAppContext) {
    let mut config = crate::workspace::toolbar::Config::default();
    config.ai.enabled = true;
    config.ai.consent = true;
    config.ai.endpoint = "https://writing.example.com/v1".into();
    config.ai.model = "default".into();
    let (setup, cx) = setup_from(cx, &[], &[], Some(json!({ "editing_toolbar": config })));
    let view = open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    toolbar_click(cx, "AI");
    toolbar_click(cx, "ai-model-target-fast");
    view.update(cx, |view, _| view.model_choices_for_test(vec!["first".into(), "fast".into()]));
    toolbar_click(cx, "ai-models");
    press(cx, "down");
    press(cx, "enter");

    let ai = &saved(&setup)["editing_toolbar"]["ai"];
    assert_eq!(ai["model"], "default");
    assert_eq!(ai["routing"]["fast_model"], "fast");
    assert!(ai["routing"]["reasoning_model"].is_null());

    toolbar_click(cx, "ai-models");
    assert!(view.read_with(cx, |view, _| view.has_model_choices_for_test()));
    press(cx, "escape");
    assert!(!view.read_with(cx, |view, _| view.has_model_choices_for_test()));
    toolbar_click(cx, "ai-model-target-reasoning");
    assert_eq!(saved(&setup)["editing_toolbar"]["ai"]["routing"]["fast_model"], "fast");
}

#[gpui::test]
fn an_old_ai_configuration_stays_valid_when_unrelated_settings_change(cx: &mut TestAppContext) {
    let mut config = crate::workspace::toolbar::Config::default();
    config.ai.enabled = true;
    config.ai.consent = true;
    config.ai.endpoint = "https://writing.example.com/v1".into();
    config.ai.model = "saved-default".into();
    let mut initial = json!({ "editing_toolbar": config });
    let ai = initial["editing_toolbar"]["ai"].as_object_mut().expect("AI settings");
    ai.remove("routing");
    let (setup, cx) = setup_from(cx, &[], &[], Some(initial));
    open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    toolbar_click(cx, "independent");
    assert_eq!(saved(&setup)["editing_toolbar"]["independent"], true);
    let ai = &saved(&setup)["editing_toolbar"]["ai"];
    assert_eq!(ai["model"], "saved-default");
    assert!(ai["routing"]["fast_model"].is_null());
    assert!(ai["routing"]["reasoning_model"].is_null());
}
