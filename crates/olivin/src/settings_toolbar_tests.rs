use super::*;

pub(super) fn toolbar_input(cx: &mut VisualTestContext, key: &str, value: &str) {
    toolbar_click(cx, key);
    press(cx, "secondary-a");
    cx.simulate_input(value);
    repaint(cx);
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
