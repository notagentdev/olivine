use super::*;

#[gpui::test]
fn invalid_limits_keep_the_previous_value_and_blank_removes_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Report.base", "views: [{type: table, limit: 7}]\n")]);
    let (_, cx) = open(cx, &fixture, &["Report.base"]);
    click(cx, "base-toolbar-results");
    click(cx, "base-results-limit");
    for input in ["1.5", "-1"] {
        replace_text(cx, "base-form-value", input);
        click(cx, "base-form-save");
        assert_eq!(saved_base(&fixture).views[0].limit, Some(7));
    }
    replace_text(cx, "base-form-value", "  ");
    click(cx, "base-form-save");
    assert_eq!(saved_base(&fixture).views[0].limit, None);
}
