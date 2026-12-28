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
fn a_new_theme_starts_from_the_one_on_screen(cx: &mut TestAppContext) {
    let (setup, cx) = setup_from(cx, &[], &[], Some(json!({"theme":"dark"})));
    let folder = setup.file.with_file_name("themes");
    let page = cx.read(|app| u32::from(gpui::Rgba::from(theme(app).background)) >> 8);
    cx.update(|_, cx| cx.set_global(ThemeCatalog::load(&folder)));
    open_settings(cx, &setup);
    section(cx, "appearance");
    reveal(cx, "settings-theme-from-this");
    click_on(cx, "settings-theme-from-this");
    // The theme on screen is written as a new file and becomes the theme.
    assert_eq!(saved(&setup)["theme"], "dark copy");
    let file = folder.join("dark copy.json");
    let json: Value = serde_json::from_slice(&fs::read(&file).expect("the new theme file")).expect("theme json");
    assert_eq!(json["name"], "dark copy");
    let written = json["export"]["pageBg"].as_str().expect("the page colour").trim_start_matches('#');
    assert_eq!(u32::from_str_radix(written, 16).ok(), Some(page), "the page of the theme on screen");
}

#[gpui::test]
fn a_theme_that_cannot_be_made_is_shown_under_one_heading(cx: &mut TestAppContext) {
    use crate::settings_view::Item;
    let (setup, cx) = setup_from(cx, &[], &[], None);
    // The folder of the theme files is a plain file, so no theme can be written there.
    let folder = setup.file.with_file_name("themes");
    fs::create_dir_all(folder.parent().expect("the temporary folder")).expect("the temporary folder");
    fs::write(&folder, "{}").expect("a plain file where the folder should be");
    cx.update(|_, cx| cx.set_global(ThemeCatalog::load(&folder)));
    let view = open_settings(cx, &setup);
    section(cx, "appearance");
    reveal(cx, "settings-theme-from-this");
    click_on(cx, "settings-theme-from-this");
    let faults = cx.update(|_, cx| theme_catalog(cx).faults().to_vec());
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(faults[0].to_string().contains("themes"), "{}", faults[0]);
    reveal(cx, "settings-theme-fault-0");
    repaint(cx);
    assert!(cx.debug_bounds("settings-theme-fault-0").is_some(), "the fault is drawn in the page");
    let headings = view
        .update_in(cx, |view, window, cx| view.appearance_items_for_test(window, cx))
        .into_iter()
        .filter(|item| matches!(item, Item::Heading("Theme files")))
        .count();
    assert_eq!(headings, 1, "one heading names the theme files, however many faults there are");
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

#[gpui::test]
fn the_mouse_previews_a_theme_and_leaving_puts_it_back(cx: &mut TestAppContext) {
    let (setup, cx) = setup_from(cx, &[], &[], Some(json!({"theme":"dark"})));
    open_settings(cx, &setup);
    section(cx, "appearance");
    reveal(cx, "settings-theme-light");
    let kept = cx.read(|app| theme(app).background);
    let light = cx.read(|app| theme_catalog(app).get("light").expect("the light theme").background);
    assert_ne!(kept, light, "the two themes look different");

    let over = bounds(cx, "settings-theme-light").center();
    cx.simulate_mouse_move(over, None, Modifiers::default());
    repaint(cx);
    assert_eq!(cx.read(|app| theme(app).background), light, "the mouse shows the theme under it");

    cx.simulate_mouse_move(point(px(2.), px(2.)), None, Modifiers::default());
    repaint(cx);
    assert_eq!(cx.read(|app| theme(app).background), kept, "leaving puts back the theme that is kept");
    assert_eq!(saved(&setup)["theme"], "dark", "a preview is not a setting");
}

#[gpui::test]
fn a_css_snippet_has_a_switch_that_is_kept_and_a_row_that_says_what_it_does(cx: &mut TestAppContext) {
    let (setup, cx) = setup_from(cx, &[], &[], None);
    // A snippets folder of its own, so that the real one is never read or written.
    let folder = setup.file.with_file_name("snippets");
    fs::create_dir_all(&folder).expect("the snippets folder");
    fs::write(folder.join("wide.css"), "h2 { color: #ff0000; }\nh1:hover { color: #00ff00; }\n").expect("a snippet");
    cx.update(|_, cx| cx.set_global(crate::snippets::Snippets::load(&folder, None)));
    open_settings(cx, &setup);
    section(cx, "appearance");
    reveal(cx, "settings-snippet-wide.css");
    repaint(cx);
    assert!(cx.debug_bounds("settings-snippet-wide.css").is_some(), "the switch of the snippet is drawn");
    assert!(cx.debug_bounds("settings-snippet-read-wide.css").is_some(), "the row says what it does");
    reveal(cx, "settings-snippets-summary");
    assert!(cx.debug_bounds("settings-snippets-summary").is_some(), "one line says how many rules apply");

    // A snippet starts off, as in Obsidian, and the switch turns it on and is kept.
    click_on(cx, "settings-snippet-wide.css");
    let kept: Value = serde_json::from_str(&fs::read_to_string(folder.join("switches.json")).expect("the switches"))
        .expect("the switches are json");
    assert_eq!(kept["wide.css"], true);
    assert!(cx.read(crate::snippets::note).is_some(), "the note is drawn with the snippet that is on");
}
