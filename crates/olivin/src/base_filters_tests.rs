use super::*;

#[gpui::test]
fn the_remaining_expression_can_be_edited_after_removing_the_first_filter(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Report.base", "filters: 'file.ext == \"md\"'\nviews: [{type: table}]\n")]);
    let (_, cx) = open(cx, &fixture, &["Report.base"]);
    click(cx, "base-toolbar-filter");
    click(cx, "base-filter-add-all");
    replace_text(cx, "base-filter-expression-all-1", "file.name == \"春.md\"");
    click(cx, "base-filter-remove-all-0");
    assert_eq!(saved_base(&fixture).filters, Some(Filter::And(vec![Filter::Expr("file.name == \"春.md\"".into())])));
    replace_text(cx, "base-filter-expression-all-0", "true");
    assert_eq!(saved_base(&fixture).filters, Some(Filter::And(vec![Filter::Expr("true".into())])));
}
