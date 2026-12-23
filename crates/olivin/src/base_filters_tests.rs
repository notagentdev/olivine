use super::*;

#[gpui::test]
fn editing_a_scalar_filter_wraps_it_without_changing_the_other_scope(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("Report.base", "filters: 'true'\nviews: [{type: table, filters: 'false'}]")]);
    let (_, cx) = open(cx, &f, &["Report.base"]);
    click(cx, "base-toolbar-filter");
    click(cx, "base-filter-group-all");
    click(cx, "base-filter-conjunction-all-1");
    click(cx, "base-filter-add-all-1");
    replace_text(cx, "base-filter-expression-all-1-0", "file.size > 0");
    let file = saved_base(&f);
    assert_eq!(
        file.filters,
        Some(Filter::And(vec![Filter::Expr("true".into()), Filter::Or(vec![Filter::Expr("file.size > 0".into())])]))
    );
    assert_eq!(file.views[0].filters, Some(Filter::Expr("false".into())));
}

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
