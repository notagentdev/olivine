use super::*;

/// The text of the one expression the root filter holds, as the pickers wrote it.
fn expression(fixture: &Fixture) -> String {
    match saved_base(fixture).filters {
        Some(Filter::And(rows)) => match rows.as_slice() {
            [Filter::Expr(text)] => text.clone(),
            other => panic!("one row: {other:?}"),
        },
        other => panic!("the root holds the row: {other:?}"),
    }
}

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
fn a_filter_row_is_made_with_the_property_operator_and_value_pickers(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("Report.base", "views: [{type: table, order: [status]}]\n"),
        ("A.md", "---\nstatus: done\n---\nA\n"),
        ("B.md", "---\nstatus: open\n---\nB\n"),
    ]);
    let (_, cx) = open(cx, &fixture, &["Report.base"]);
    click(cx, "base-toolbar-filter");
    // An empty row is made with the pickers, not by typing.
    click(cx, "base-filter-add-all");
    assert!(cx.debug_bounds("base-filter-expression-all-0").is_some());
    click(cx, "base-filter-property-all-0");
    assert!(
        cx.debug_bounds("base-filter-choice-status").is_some(),
        "the property picker lists the property the notes hold"
    );
    click(cx, "base-filter-choice-status");
    let picked = expression(&fixture);
    assert!(picked.starts_with("status ==") && picked.ends_with("\"\""), "an empty value: {picked}");
    click(cx, "base-filter-operator-all-0");
    assert!(cx.debug_bounds("base-filter-operator-choice-1").is_some(), "the operator picker lists the operators");
    click(cx, "base-filter-operator-choice-1");
    let negated = expression(&fixture);
    assert!(negated.starts_with("status !="), "is not: {negated}");
    click(cx, "base-filter-value-all-0");
    assert!(cx.debug_bounds("base-filter-choice-done").is_some(), "the value picker lists the values the notes hold");
    click(cx, "base-filter-choice-done");
    let chosen = expression(&fixture);
    assert!(chosen.starts_with("status !=") && chosen.contains("done"), "the value picked: {chosen}");
    // The code button shows the expression itself, and it is typed as it is.
    click(cx, "base-filter-code-all-0");
    assert!(cx.debug_bounds("base-filter-expression-all-0").is_some(), "the code button shows the expression");
    replace_text(cx, "base-filter-expression-all-0", "status == \"open\"");
    assert_eq!(expression(&fixture), "status == \"open\"", "the expression is typed as it is");
    // The button brings the pickers back: the operator can be chosen again.
    click(cx, "base-filter-code-all-0");
    click(cx, "base-filter-operator-all-0");
    click(cx, "base-filter-operator-choice-0");
    let back = expression(&fixture);
    assert!(back.starts_with("status =="), "the pickers are back: {back}");
}

#[gpui::test]
fn a_checkbox_property_is_picked_with_true_or_false(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("Report.base", "views: [{type: table, order: [file.name]}]\n"),
        ("A.md", "---\narchived: true\n---\nA\n"),
        ("B.md", "---\narchived: false\n---\nB\n"),
    ]);
    let (_, cx) = open(cx, &fixture, &["Report.base"]);
    click(cx, "base-toolbar-filter");
    click(cx, "base-filter-add-all");
    click(cx, "base-filter-property-all-0");
    click(cx, "base-filter-choice-archived");
    assert_eq!(expression(&fixture), "archived == true");
    assert!(cx.debug_bounds("base-filter-check-all-0-true").is_some());
    click(cx, "base-filter-check-all-0-false");
    assert_eq!(expression(&fixture), "archived == false");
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
