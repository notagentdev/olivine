use super::*;

#[gpui::test]
fn missing_app_data_prevents_ocr_download(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    let view = open_settings(cx, &setup);
    view.update(cx, |view, _| view.ocr_dir = None);
    type_in(cx, "search", "Search text in pictures");
    click_on(cx, "settings-search-images");
    click_on(cx, "settings-ocr-download");
    bounds(cx, "settings-ocr-error");
    assert!(!view.read_with(cx, |view, _| view.search.images));
}

#[gpui::test]
fn one_invalid_folder_rejects_the_whole_downrank_list(cx: &mut TestAppContext) {
    let (setup, cx) = setup_from(cx, &[], &[], Some(json!({"search_downranked":["Old"]})));
    let view = open_settings(cx, &setup);
    section(cx, "search");
    reveal(cx, "settings-field-downranked");
    click_on(cx, "settings-field-downranked");
    press(cx, "secondary-a");
    cx.update(|_, app| app.write_to_clipboard(ClipboardItem::new_string("新\n..\nOther".into())));
    press(cx, "secondary-v");
    section(cx, "editor");
    assert!(marked(cx, &view, FieldId::Downranked));
    assert_eq!(saved(&setup)["search_downranked"], json!(["Old"]));
}

#[gpui::test]
fn search_accepts_zero_and_maximum_but_not_overflow(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    let view = open_settings(cx, &setup);
    section(cx, "search");
    for (input, expected, invalid) in [(" 20 ", 20, false), ("21", 20, true), ("65536", 20, true), ("0", 0, false)] {
        type_in(cx, "name", input);
        assert_eq!(marked(cx, &view, FieldId::Weight("name")), invalid);
        assert_eq!(saved(&setup)["search_weights"]["name"], expected);
    }
}

#[gpui::test]
fn each_search_weight_is_saved_independently_of_recency(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "search");
    let mut weights = json!({});
    for (i, w) in crate::settings::WEIGHTS.iter().enumerate() {
        reveal(cx, &format!("settings-field-{}", w.key));
        type_in(cx, w.key, &(i + 10).to_string());
        weights[w.key] = json!(i + 10);
    }
    reveal(cx, "settings-recency-Day");
    for period in ["Day", "Month", "Off"] {
        click_on(cx, &format!("settings-recency-{period}"));
        assert_eq!(saved(&setup)["search_recency"], period.to_lowercase());
        assert_eq!(saved(&setup)["search_weights"], weights);
    }
}
