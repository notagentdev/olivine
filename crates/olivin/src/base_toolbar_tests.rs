use super::*;

#[gpui::test]
fn escape_only_collapses_an_empty_search(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("Report.base", "views: [{type: table}]"), ("春.md", "one")]);
    let (ws, cx) = open(cx, &f, &["Report.base"]);
    click(cx, "base-toolbar-search");
    cx.simulate_input("春");
    keys(cx, "escape");
    assert!(ws.read_with(cx, |w, _| active_base(w).search_open));
    keys(cx, "secondary-a backspace escape");
    assert!(!ws.read_with(cx, |w, _| active_base(w).search_open));
}

#[gpui::test]
fn toolbar_new_numbers_notes_beside_the_base(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("A B/Report.base", "views: [{type: list}]"), ("A B/Untitled.md", "keep")]);
    let (_, cx) = open(cx, &f, &["A B/Report.base"]);
    click(cx, "base-toolbar-new");
    assert_eq!(disk(&f, "A B/Untitled.md"), "keep");
    assert!(f.root.join("A B").join("Untitled 1.md").exists());
}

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
