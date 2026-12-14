use super::*;

#[gpui::test]
fn list_options_preserve_spaces_around_a_unicode_separator(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("Report.base", "views: [{type: list}]")]);
    let (_, cx) = open(cx, &f, &["Report.base"]);
    click(cx, "base-toolbar-views");
    for value in ["none", "bullet"] {
        click(cx, &format!("base-option-markers-{value}"));
        assert_eq!(saved_base(&f).views[0].option_text("markers"), Some(value));
    }
    click(cx, "base-option-indentProperties");
    click(cx, "base-option-separator");
    replace_text(cx, "base-form-value", " · ");
    click(cx, "base-form-save");
    let file = saved_base(&f);
    assert_eq!(file.views[0].option_text("separator"), Some(" · "));
    assert_eq!(file.views[0].option_bool("indentProperties"), Some(true));
}

#[gpui::test]
fn card_image_selection_can_be_cleared_without_resetting_fit(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("Report.base", "views: [{type: cards, order: [cover]}]")]);
    let (_, cx) = open(cx, &f, &["Report.base"]);
    click(cx, "base-toolbar-views");
    click(cx, "base-option-imageFit-contain");
    click(cx, "base-option-image");
    click(cx, "base-pick-cover");
    assert_eq!(saved_base(&f).views[0].option_text("image"), Some("cover"));
    click(cx, "base-option-image");
    click(cx, "base-pick-none");
    let file = saved_base(&f);
    assert_eq!(file.views[0].option_text("image"), Some(""));
    assert_eq!(file.views[0].option_text("imageFit"), Some("contain"));
}

#[gpui::test]
fn aspect_ratio_requires_a_positive_finite_number(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("Report.base", "views: [{type: cards}]")]);
    let (ws, cx) = open(cx, &f, &["Report.base"]);
    click(cx, "base-toolbar-views");
    click(cx, "base-option-imageAspectRatio");
    for value in ["oops", "0", "-1", "NaN", "inf"] {
        replace_text(cx, "base-form-value", value);
        click(cx, "base-form-save");
        assert_eq!(saved_base(&f).views[0].option_number("imageAspectRatio"), None);
        ws.read_with(cx, |w, _| assert_eq!(w.status.as_deref(), Some("Enter a positive number")));
    }
    replace_text(cx, "base-form-value", "1.5");
    click(cx, "base-form-save");
    assert_eq!(saved_base(&f).views[0].option_number("imageAspectRatio"), Some(1.5));
}

#[gpui::test]
fn deleting_an_earlier_view_keeps_the_selected_view(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("Report.base", "views: [{type: table, name: First}, {type: list, name: Second}]")]);
    let (ws, cx) = open(cx, &f, &["Report.base"]);
    click(cx, "base-toolbar-views");
    click(cx, "base-view-1");
    click(cx, "base-view-delete-0");
    ws.read_with(cx, |w, _| assert_eq!(active_base(w).current().unwrap().name.as_deref(), Some("Second")));
    assert_eq!(saved_base(&f).views.len(), 1);
}

#[gpui::test]
fn manual_group_names_are_trimmed_unique_and_reset_on_ungroup(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("Report.base", "views: [{type: table, order: [file.name]}]")]);
    let (_, cx) = open(cx, &f, &["Report.base"]);
    click(cx, "base-toolbar-group");
    click(cx, "base-group-property");
    click(cx, "base-pick-file.name");
    click(cx, "base-group-manual");
    click(cx, "base-group-hide");
    for label in [" 京都 ", "京都", " "] {
        click(cx, "base-group-add");
        replace_text(cx, "base-form-value", label);
        click(cx, "base-form-save");
    }
    assert_eq!(saved_base(&f).views[0].group_order, Some(vec![Some("京都".into())]));
    click(cx, "base-group-property");
    click(cx, "base-pick-none");
    let file = saved_base(&f);
    assert!(file.views[0].group_order.is_none() && file.views[0].group_by.is_none());
}

#[gpui::test]
fn duplicate_sort_and_out_of_bounds_moves_keep_a_single_key(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("Report.base", "views: [{type: table, order: [file.name]}]")]);
    let (_, cx) = open(cx, &f, &["Report.base"]);
    click(cx, "base-toolbar-sort");
    for _ in 0..2 {
        click(cx, "base-sort-add");
        click(cx, "base-pick-file.name");
    }
    click(cx, "base-sort-up-0");
    click(cx, "base-sort-down-0");
    let file = saved_base(&f);
    assert_eq!(file.views[0].sort.len(), 1);
    assert_eq!(file.views[0].sort[0].property, "file.name");
}

#[gpui::test]
fn csv_doubles_quotes_but_clipboard_keeps_plain_values(cx: &mut TestAppContext) {
    let f = Fixture::new(&[
        ("Report.base", "filters: 'file.ext == \"md\"'\nviews: [{type: table, name: Data, order: [note.title]}]"),
        ("a.md", "---\ntitle: 'Hi, \"京都\"'\n---\n"),
    ]);
    let (_, cx) = open(cx, &f, &["Report.base"]);
    click(cx, "base-toolbar-results");
    click(cx, "base-results-copy");
    assert!(cx.read_from_clipboard().unwrap().text().unwrap().ends_with("\nHi, \"京都\"\n"));
    click(cx, "base-toolbar-results");
    click(cx, "base-results-export");
    assert!(disk(&f, "Report - Data.csv").ends_with("\n\"Hi, \"\"京都\"\"\"\n"));
}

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
