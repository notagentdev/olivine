use super::*;

#[gpui::test]
fn a_file_cannot_be_used_as_the_parent_of_a_new_base_or_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Report.base", "views: [{type: table}]")]);
    let (ws, cx) = open(cx, &fixture, &["Report.base"]);
    let parent = path("Report.base");
    let view = ws.update(cx, |ws, cx| {
        assert!(ws.new_base_file(Some(&parent), cx).is_none());
        assert!(ws.status.as_deref().unwrap().contains("cannot create Untitled.base"));
        active_base(ws).view.clone()
    });
    emit(cx, &view, BaseViewEvent::NewNote { place: NotePlace::Folder(Some(parent)), properties: vec![] });
    assert!(ws.read_with(cx, |ws, _| ws.status.as_deref().unwrap().contains("cannot create note")));
    assert_eq!(disk(&fixture, "Report.base"), "views: [{type: table}]");
}

#[gpui::test]
fn stale_layout_changes_cannot_overwrite_a_different_view(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("Report.base", "views: [{type: table, name: One}, {type: table, name: Two}]")]);
    let (ws, cx) = open(cx, &f, &["Report.base"]);
    let view = ws.read_with(cx, |w, _| active_base(w).view.clone());
    let mut layout = saved_base(&f).views[0].clone();
    layout.limit = Some(5);
    click(cx, "base-toolbar-views");
    click(cx, "base-view-1");
    keys(cx, "escape");
    emit(cx, &view, BaseViewEvent::ViewChanged(layout));
    assert!(saved_base(&f).views.iter().all(|v| v.limit.is_none()));
}

#[gpui::test]
fn edits_skip_non_notes_and_report_a_missing_note(cx: &mut TestAppContext) {
    let original = "views: [{type: table}]";
    let f = Fixture::new(&[("Report.base", original)]);
    let (ws, cx) = open(cx, &f, &["Report.base"]);
    let view = ws.read_with(cx, |w, _| active_base(w).view.clone());
    for name in ["Report.base", "gone.md"] {
        emit(
            cx,
            &view,
            BaseViewEvent::SetProperty {
                path: path(name),
                key: "amount".into(),
                value: Some(PropertyValue::Number(3.)),
            },
        );
    }
    assert_eq!(disk(&f, "Report.base"), original);
    assert!(!f.root.join("gone.md").exists());
    ws.read_with(cx, |w, _| assert!(w.status.as_deref().unwrap().contains("gone.md")));
}

#[gpui::test]
fn explicit_note_folder_takes_precedence_over_the_base_parent(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("Reports/Report.base", "views: [{type: table}]"), ("Notes/Untitled.md", "keep")]);
    let (ws, cx) = open(cx, &f, &["Reports/Report.base"]);
    let view = ws.read_with(cx, |w, _| active_base(w).view.clone());
    emit(
        cx,
        &view,
        BaseViewEvent::NewNote {
            place: NotePlace::Folder(Some(path("Notes"))),
            properties: vec![("score".into(), PropertyValue::Number(3.))],
        },
    );
    assert_eq!(disk(&f, "Notes/Untitled.md"), "keep");
    assert!(disk(&f, "Notes/Untitled 1.md").contains("score: 3"));
}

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
