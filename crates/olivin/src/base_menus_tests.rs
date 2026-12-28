use super::*;

#[gpui::test]
fn column_summary_can_be_replaced_and_cleared(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("Report.base", "views: [{type: table, order: [file.size]}]")]);
    let (ws, cx) = open(cx, &f, &["Report.base"]);
    let view = ws.read_with(cx, |w, _| active_base(w).view.clone());
    for index in [1, 4, 0] {
        emit(
            cx,
            &view,
            BaseViewEvent::Menu { menu: BaseMenu::Column("file.size".into()), position: point(px(420.), px(130.)) },
        );
        click(cx, "base-column-summarize");
        click(cx, &format!("base-summary-{index}"));
        let file = saved_base(&f);
        assert_eq!(file.views[0].summaries.len(), usize::from(index != 0));
        if index == 4 {
            assert_eq!(file.views[0].summaries[0].1, "Sum");
        }
    }
}

#[gpui::test]
fn hiding_a_renamed_column_preserves_its_display_name(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("Report.base", "views: [{type: table, order: [file.name, file.size]}]")]);
    let (ws, cx) = open(cx, &f, &["Report.base"]);
    let view = ws.read_with(cx, |w, _| active_base(w).view.clone());
    let menu =
        || BaseViewEvent::Menu { menu: BaseMenu::Column("file.size".into()), position: point(px(420.), px(130.)) };
    emit(cx, &view, menu());
    click(cx, "base-column-rename");
    replace_text(cx, "base-header-name", "Größe");
    click(cx, "base-header-save");
    emit(cx, &view, menu());
    click(cx, "base-column-hide");
    let file = saved_base(&f);
    assert_eq!(file.views[0].order, ["file.name"]);
    assert_eq!(file.display_name("file.size"), Some("Größe"));
}

#[gpui::test]
#[ignore = "draft of a stopped coverage lane: fails, not triaged"]
fn replacing_a_base_menu_copies_the_path_of_the_first_selected_row(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("Report.base", "views: [{type: table}]"), ("春.md", "hello"), ("b.md", "")]);
    let (ws, cx) = open(cx, &f, &["Report.base"]);
    let view = ws.read_with(cx, |w, _| active_base(w).view.clone());
    for menu in [BaseMenu::Column("file.name".into()), BaseMenu::Files(vec![path("春.md"), path("b.md")])] {
        emit(cx, &view, BaseViewEvent::Menu { menu, position: point(px(420.), px(130.)) });
    }
    click(cx, "base-file-item-0-6");
    assert_eq!(cx.read_from_clipboard().unwrap().text().as_deref(), Some("春.md"));
    assert!(cx.debug_bounds("base-menu").is_none());
}

#[gpui::test]
fn place_menu_copies_coordinates_and_writes_the_camera_of_the_view(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("Report.base", "views: [{type: map, coordinates: note.where, defaultZoom: 5}]\n")]);
    let (ws, cx) = open(cx, &f, &["Report.base"]);
    let view = ws.read_with(cx, |w, _| active_base(w).view.clone());
    let at = olivin_bases::map::LatLng::new(48.85, 2.35).unwrap();
    let place =
        || BaseViewEvent::Menu { menu: BaseMenu::Place { at, zoom: 7.25 }, position: point(px(420.), px(130.)) };

    emit(cx, &view, place());
    click(cx, "base-map-copy");
    assert_eq!(cx.read_from_clipboard().unwrap().text().as_deref(), Some("48.85, 2.35"));

    emit(cx, &view, place());
    click(cx, "base-map-center");
    assert_eq!(saved_base(&f).views[0].option_text("center"), Some("[48.85, 2.35]".into()));

    emit(cx, &view, place());
    click(cx, "base-map-zoom");
    assert_eq!(saved_base(&f).views[0].option_number("defaultZoom"), Some(7.3), "a tenth of a zoom");

    emit(cx, &view, place());
    click(cx, "base-map-new");
    let note = disk(&f, "Untitled.md");
    assert!(note.contains("where:"), "the marker property is filled: {note}");
    assert!(note.contains("48.85") && note.contains("2.35"), "the two parts of the list: {note}");
}

#[gpui::test]
fn open_from_file_menu_replaces_the_base_tab(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("Report.base", "views: [{type: table}]"), ("春.md", "hello")]);
    let (ws, cx) = open(cx, &f, &["Report.base"]);
    let view = ws.read_with(cx, |w, _| active_base(w).view.clone());
    emit(
        cx,
        &view,
        BaseViewEvent::Menu { menu: BaseMenu::Files(vec![path("春.md")]), position: point(px(420.), px(130.)) },
    );
    click(cx, "base-file-open-0-false");
    assert_eq!(titles(cx, &ws), ["春"]);
}

#[gpui::test]
fn sorting_from_a_header_promotes_the_column_without_duplicate_sorts(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Report.base", "views: [{type: table, order: [file.name, file.size]}]\n")]);
    let (ws, cx) = open(cx, &fixture, &["Report.base"]);
    let view = cx.read(|app| active_base(ws.read(app)).view.clone());
    for (column, order) in [("file.name", "asc"), ("file.size", "asc"), ("file.name", "desc")] {
        emit(
            cx,
            &view,
            BaseViewEvent::Menu { menu: BaseMenu::Column(column.into()), position: point(px(420.), px(130.)) },
        );
        click(cx, &format!("base-column-{order}"));
    }
    let sorts = &saved_base(&fixture).views[0].sort;
    assert_eq!(
        sorts.iter().map(|s| (s.property.as_str(), s.direction)).collect::<Vec<_>>(),
        [("file.name", Direction::Desc), ("file.size", Direction::Asc)]
    );
}

#[gpui::test]
fn open_from_file_menu_shows_a_whiteboard_that_is_already_open(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("board.canvas", ""), ("Report.base", "views: [{type: table}]")]);
    for new_tab in ["true", "false"] {
        let (ws, cx) = open(cx, &f, &["board.canvas", "Report.base"]);
        let view = ws.read_with(cx, |w, _| active_base(w).view.clone());
        let menu = BaseMenu::Files(vec![path("board.canvas")]);
        emit(cx, &view, BaseViewEvent::Menu { menu, position: point(px(420.), px(130.)) });
        click(cx, &format!("base-file-open-0-{new_tab}"));
        assert_eq!(titles(cx, &ws).len(), 2, "no second copy: two copies would save over each other");
        assert_eq!(crate::ui_tests::active_path(cx, &ws).as_deref(), Some("board.canvas"));
    }
}
