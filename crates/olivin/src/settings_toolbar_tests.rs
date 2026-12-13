use super::*;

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
    toolbar_click(cx, "reset-Font");
    assert_ne!(saved(&setup)["editing_toolbar"]["fonts"][0], "#11335588");
    assert_eq!(saved(&setup)["editing_toolbar"]["backgrounds"][0], "#11335588");
}
