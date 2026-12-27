use super::*;

#[gpui::test]
fn font_size_buttons_go_on_past_30_and_below_10(cx: &mut TestAppContext) {
    let (setup, cx) = setup_from(cx, &[], &[], Some(json!({"font_size":29})));
    open_settings(cx, &setup);
    section(cx, "appearance");
    reveal(cx, "settings-font-size-more");
    for size in [30, 31, 32] {
        click_on(cx, "settings-font-size-more");
        assert_eq!(saved(&setup)["font_size"], size);
    }
    for _ in 0..24 {
        click_on(cx, "settings-font-size-less");
    }
    assert_eq!(saved(&setup)["font_size"], 8);
}

#[gpui::test]
fn changing_theme_preserves_custom_accent_and_typefaces(cx: &mut TestAppContext) {
    let (setup, cx) = setup_from(
        cx,
        &[],
        &[],
        Some(
            json!({"theme":"dark","accent":"purple","interface_font":"UI", "text_font":"Book", "monospace_font":"Code"}),
        ),
    );
    open_settings(cx, &setup);
    section(cx, "appearance");
    reveal(cx, "settings-theme-light");
    click_on(cx, "settings-theme-light");
    let settings = saved(&setup);
    assert_eq!(settings["theme"], "light");
    assert_eq!(settings["accent"], "purple");
    assert_eq!(settings["interface_font"], "UI");
    assert_eq!(settings["text_font"], "Book");
    assert_eq!(settings["monospace_font"], "Code");
    assert_eq!(cx.read(accent), Some(Hue::Purple));
}
