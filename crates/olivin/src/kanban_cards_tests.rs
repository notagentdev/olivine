use super::*;

#[gpui::test]
fn missing_card_template_leaves_the_board_and_vault_unchanged(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work.md", BOARD)]);
    let (ws, cx) = open(cx, &fixture);
    let view = active(&ws, cx);
    emit(&view, KanbanEvent::SettingsChanged(Map::from_iter([("new-note-template".into(), "Missing.md".into())])), cx);
    let before = cx.read(|app| view.read(app).board().clone());
    emit(&view, KanbanEvent::NewNoteFromCard((0, 0)), cx);
    cx.read(|app| assert_eq!(view.read(app).board(), &before));
    assert!(!fixture.root.join("First.md").exists());
}
