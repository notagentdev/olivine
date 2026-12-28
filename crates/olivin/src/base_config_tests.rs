use super::*;

/// Scrolls the base menu until the row is inside it: a settings page taller than the
/// menu keeps painting the rows below the fold, but a click down there reaches nothing.
fn scroll_menu_to(cx: &mut VisualTestContext, key: &str) {
    for _ in 0..10 {
        let panel = bounds(cx, "base-menu");
        let center = bounds(cx, key).center();
        if panel.contains(&center) {
            return;
        }
        let dy = if center.y < panel.origin.y { 300. } else { -300. };
        cx.simulate_event(gpui::ScrollWheelEvent {
            position: panel.center(),
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(dy))),
            modifiers: gpui::Modifiers::none(),
            touch_phase: gpui::TouchPhase::Moved,
        });
        repaint(cx);
    }
}

/// Brings a menu row into sight, then clicks it.
fn press(cx: &mut VisualTestContext, key: &str) {
    scroll_menu_to(cx, key);
    click(cx, key);
}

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
fn map_settings_write_and_clear_the_keys_of_the_view(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("Report.base", "views: [{type: map}]\n"), ("Rome.md", "---\nwhere: 41.9, 12.5\n---\n")]);
    let (ws, cx) = open(cx, &f, &["Report.base"]);
    click(cx, "base-toolbar-views");
    press(cx, "base-option-coordinates");
    click(cx, "base-pick-note.where");
    assert_eq!(saved_base(&f).views[0].option_text("coordinates"), Some("note.where"));
    press(cx, "base-option-coordinates");
    click(cx, "base-pick-none");
    assert_eq!(saved_base(&f).views[0].option_text("coordinates"), None);

    press(cx, "base-option-mapHeight");
    replace_text(cx, "base-form-value", "640");
    click(cx, "base-form-save");
    assert_eq!(saved_base(&f).views[0].option_number("mapHeight"), Some(640.));

    press(cx, "base-option-center");
    replace_text(cx, "base-form-value", "[41.9, 12.5]");
    click(cx, "base-form-save");
    assert_eq!(saved_base(&f).views[0].option_text("center"), Some("[41.9, 12.5]"));

    for (key, value, zoom) in [("defaultZoom", "3.5", 3.5), ("minZoom", "2", 2.), ("maxZoom", "18", 18.)] {
        press(cx, &format!("base-option-{key}"));
        replace_text(cx, "base-form-value", value);
        click(cx, "base-form-save");
        let shown = ws.read_with(cx, |w, _| active_base(w).current().and_then(|view| view.option_number(key)));
        let file = disk(&f, "Report.base");
        assert_eq!(
            BaseFile::parse(&file).unwrap().views[0].option_number(key),
            Some(zoom),
            "{key} in the shown view: {shown:?}, status: {:?}\n{file}",
            crate::ui_tests::status(cx, &ws)
        );
    }
    press(cx, "base-option-defaultZoom");
    replace_text(cx, "base-form-value", "25");
    click(cx, "base-form-save");
    assert_eq!(saved_base(&f).views[0].option_number("defaultZoom"), Some(3.5), "a zoom outside 0 to 24 is refused");
    assert_eq!(crate::ui_tests::status(cx, &ws).as_deref(), Some("Enter a zoom from 0 to 24"));

    // A refused value keeps the form open: the row list comes back with its button.
    click(cx, "base-toolbar-views");
    press(cx, "base-option-mapTiles");
    replace_text(cx, "base-form-value", "http://t/light/{z}/{x}/{y} http://t/light2/{z}/{x}/{y}");
    click(cx, "base-form-save");
    assert_eq!(saved_base(&f).views[0].option_texts("mapTiles").len(), 2);
    press(cx, "base-option-mapTiles");
    replace_text(cx, "base-form-value", " ");
    click(cx, "base-form-save");
    assert!(saved_base(&f).views[0].option_texts("mapTiles").is_empty());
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
fn an_excluded_group_can_be_added_back_to_manual_order(cx: &mut TestAppContext) {
    let f = Fixture::new(&[
        ("Report.base", "filters: 'file.ext == \"md\"'\nviews: [{type: table, order: [file.name]}]"),
        ("one.md", "one"),
    ]);
    let (_, cx) = open(cx, &f, &["Report.base"]);
    for id in ["base-toolbar-group", "base-group-property", "base-pick-file.name", "base-group-manual"] {
        click(cx, id);
    }
    let initial = saved_base(&f).views[0].group_order.clone().unwrap();
    assert_eq!(initial.len(), 1);
    click(cx, "base-group-toggle-0");
    assert_eq!(saved_base(&f).views[0].group_order, Some(vec![]));
    click(cx, "base-group-toggle-0");
    assert_eq!(saved_base(&f).views[0].group_order, Some(initial));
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
    let original = saved_base(&f).views[0].sort[0].direction;
    click(cx, "base-sort-turn-0");
    assert_ne!(saved_base(&f).views[0].sort[0].direction, original);
    click(cx, "base-sort-turn-0");
    assert_eq!(saved_base(&f).views[0].sort[0].direction, original);
    click(cx, "base-sort-up-0");
    click(cx, "base-sort-down-0");
    let file = saved_base(&f);
    assert_eq!(file.views[0].sort.len(), 1);
    assert_eq!(file.views[0].sort[0].property, "file.name");
}

#[gpui::test]
fn csv_doubles_quotes_but_clipboard_keeps_plain_values(cx: &mut TestAppContext) {
    let f = Fixture::new(&[
        (
            "Report.base",
            "filters: 'file.ext == \"md\"'\nviews: [{type: table, name: Data, order: [file.name, note.title]}]",
        ),
        ("a.md", "---\ntitle: 'Hi, \"京都\"'\n---\n"),
    ]);
    let (_, cx) = open(cx, &f, &["Report.base"]);
    click(cx, "base-toolbar-results");
    click(cx, "base-results-copy");
    assert!(cx.read_from_clipboard().unwrap().text().unwrap().ends_with("\tHi, \"京都\"\n"));
    click(cx, "base-toolbar-results");
    click(cx, "base-results-export");
    assert!(disk(&f, "Report - Data.csv").ends_with(",\"Hi, \"\"京都\"\"\"\n"));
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
