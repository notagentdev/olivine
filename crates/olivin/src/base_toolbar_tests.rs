use super::*;

#[gpui::test]
fn rapid_search_replacement_only_filters_by_the_last_term_and_leaves_the_base_unchanged(cx: &mut TestAppContext) {
    let source = "filters: 'file.ext == \"md\"'\nviews: [{type: table, order: [file.name]}]\n";
    let fixture = Fixture::new(&[("Report.base", source), ("Alpha.md", ""), ("春.md", "")]);
    let (ws, cx) = open(cx, &fixture, &["Report.base"]);
    click(cx, "base-toolbar-search");
    cx.simulate_input("Alpha");
    advance(cx, 100);
    replace_text(cx, "base-search-field", "春");
    advance(cx, 150);
    cx.read(|app| {
        let ws = ws.read(app);
        assert_eq!(active_base(ws).result.as_ref().unwrap().total, 1);
        assert!(result_row(ws, "春.md").is_some());
    });
    assert_eq!(disk(&fixture, "Report.base"), source);
}
