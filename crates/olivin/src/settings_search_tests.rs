use super::*;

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
