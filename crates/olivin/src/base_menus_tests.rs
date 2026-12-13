use super::*;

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
