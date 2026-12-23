use super::*;

#[gpui::test]
fn property_search_matches_renamed_headers_without_duplicating_shorthand(cx: &mut TestAppContext) {
    let f = Fixture::new(&[
        ("Report.base", "views: [{type: table, order: [team, file.name]}]"),
        ("a.md", "---\nteam: Alpha\n---\n"),
    ]);
    let (_, cx) = open(cx, &f, &["Report.base"]);
    click(cx, "base-toolbar-properties");
    bounds(cx, "base-property-toggle-team");
    assert!(cx.debug_bounds("base-property-toggle-note.team").is_none());
    click(cx, "base-property-header-team");
    replace_text(cx, "base-header-name", "Büro");
    click(cx, "base-header-save");
    click(cx, "base-toolbar-properties");
    replace_text(cx, "base-property-search", " BÜRO ");
    click(cx, "base-property-toggle-team");
    assert_eq!(saved_base(&f).views[0].order, ["file.name"]);
}

#[gpui::test]
fn editing_only_the_formula_expression_keeps_its_column(cx: &mut TestAppContext) {
    let f =
        Fixture::new(&[("Report.base", "formulas: {Amount: '2'}\nviews: [{type: table, order: [formula.Amount]}]")]);
    let (_, cx) = open(cx, &f, &["Report.base"]);
    click(cx, "base-toolbar-properties");
    click(cx, "base-formula-edit-formula.Amount");
    replace_text(cx, "base-form-expression", "2 * 8");
    click(cx, "base-form-save");
    let file = saved_base(&f);
    assert_eq!(file.formula("Amount"), Some("2 * 8"));
    assert_eq!(file.views[0].order, ["formula.Amount"]);
}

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
