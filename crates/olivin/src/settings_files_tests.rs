use super::*;

#[gpui::test]
fn pdf_palette_rejects_invalid_paste_and_resets_without_changing_highlights(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "files");
    for key in ["settings-pdf-highlight-all", "settings-pdf-colored-only", "settings-pdf-copy"] {
        reveal(cx, key);
        click_on(cx, key);
    }
    let defaults = cx.update(|_, app| app.read_from_clipboard().unwrap().text().unwrap());
    let palette = "Mint=#55FFAA, Red=#FF6060";
    for input in [palette, "bad=#GGGGGG"] {
        cx.update(|_, app| app.write_to_clipboard(ClipboardItem::new_string(input.into())));
        click_on(cx, "settings-pdf-paste");
        assert_eq!(saved(&setup)["pdf"]["palette"], palette);
    }
    click_on(cx, "settings-pdf-reset");
    let pdf = &saved(&setup)["pdf"];
    assert_eq!(pdf["palette"], defaults);
    assert_eq!(pdf["highlight_all"], true);
    assert_eq!(pdf["colored_only"], true);
}
