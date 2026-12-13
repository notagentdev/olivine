use super::*;

#[gpui::test]
fn a_duplicate_formula_name_does_not_replace_the_existing_formula(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Report.base", "formulas: {Total: '1 + 2'}\nviews: [{type: table}]\n")]);
    let (_, cx) = open(cx, &fixture, &["Report.base"]);
    click(cx, "base-toolbar-properties");
    click(cx, "base-property-add-formula");
    replace_text(cx, "base-form-value", " Total ");
    replace_text(cx, "base-form-expression", "4 * 3");
    click(cx, "base-form-save");
    assert_eq!(saved_base(&fixture).formulas, [("Total".to_owned(), "1 + 2".to_owned())]);
}
