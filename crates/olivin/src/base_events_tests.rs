use super::*;

#[gpui::test]
fn clearing_a_cell_preserves_other_properties_and_the_latest_body(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Report.base", "views: [{type: table}]\n"), ("Open space.md", "old")]);
    let (ws, cx) = open(cx, &fixture, &["Report.base"]);
    let view = cx.read(|app| active_base(ws.read(app)).view.clone());
    let name = "Open space.md";
    fs::write(fixture.root.join(name), "---\nscore: 2\nkeep: true\n---\n追記 🌲").unwrap();
    for _ in 0..2 {
        emit(cx, &view, BaseViewEvent::SetProperty { path: path(name), key: "score".into(), value: None });
        assert_eq!(disk(&fixture, name), "---\nkeep: true\n---\n追記 🌲");
    }
}
