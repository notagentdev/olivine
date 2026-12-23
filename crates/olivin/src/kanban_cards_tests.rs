use super::*;
use crate::ui_tests::{active_path, status};

#[gpui::test]
fn a_card_link_opens_the_requested_note_in_a_new_tab(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work.md", BOARD), ("Résumé.md", "# 二")]);
    let (ws, cx) = open(cx, &fixture);
    emit(&active(&ws, cx), KanbanEvent::OpenLink { target: "Résumé#二".into(), new_tab: true }, cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Résumé.md"));
    cx.read(|app| assert_eq!(ws.read(app).tabs.len(), 2));
}

#[gpui::test]
#[ignore = "draft of a stopped coverage lane: fails, not triaged"]
fn a_card_link_can_replace_the_current_tab(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work.md", BOARD), ("Résumé.md", "# 二")]);
    let (ws, cx) = open(cx, &fixture);
    emit(&active(&ws, cx), KanbanEvent::OpenLink { target: "Résumé#二".into(), new_tab: false }, cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Résumé.md"));
    cx.read(|app| assert_eq!(ws.read(app).tabs.len(), 1));
}

#[gpui::test]
fn copying_a_link_twice_reuses_the_existing_card_id(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work.md", BOARD)]);
    let (ws, cx) = open(cx, &fixture);
    let view = active(&ws, cx);
    let mut copy = || {
        emit(&view, KanbanEvent::CopyCardLink((0, 0)), cx);
        cx.update(|_, app| app.read_from_clipboard().and_then(|item| item.text())).unwrap()
    };
    assert_eq!(copy(), copy());
}

#[gpui::test]
fn a_stale_card_address_cannot_create_a_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work.md", BOARD)]);
    let (ws, cx) = open(cx, &fixture);
    let view = active(&ws, cx);
    emit(&view, KanbanEvent::CopyCardLink((0, 1)), cx);
    assert!(status(cx, &ws).is_some());
    emit(&view, KanbanEvent::NewNoteFromCard((0, 1)), cx);
    assert!(!fixture.root.join("Untitled.md").exists());
    cx.read(|app| assert_eq!(view.read(app).board(), &codec::parse(BOARD).unwrap()));
}

#[gpui::test]
fn a_card_note_in_the_configured_folder_never_overwrites_a_namesake(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work.md", BOARD), ("東京/First.md", "original")]);
    let (ws, cx) = open(cx, &fixture);
    let view = active(&ws, cx);
    emit(&view, KanbanEvent::SettingsChanged(Map::from_iter([("new-note-folder".into(), "東京".into())])), cx);
    emit(&view, KanbanEvent::NewNoteFromCard((0, 0)), cx);
    assert_eq!(disk(&fixture, "東京/First.md"), "original");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("東京/First 1.md"));
}

#[gpui::test]
fn invalid_card_note_paths_are_reported_before_creating_a_file(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work.md", BOARD)]);
    let (ws, cx) = open(cx, &fixture);
    let view = active(&ws, cx);
    for (field, message) in
        [("new-note-template", "Invalid Kanban template path"), ("new-note-folder", "Invalid Kanban note folder")]
    {
        emit(&view, KanbanEvent::SettingsChanged(Map::from_iter([(field.into(), "../bad".into())])), cx);
        emit(&view, KanbanEvent::NewNoteFromCard((0, 0)), cx);
        assert_eq!(status(cx, &ws).as_deref(), Some(message));
        assert!(!fixture.root.join("First.md").exists());
    }
}

#[gpui::test]
fn the_board_picker_excludes_plain_notes_and_the_source(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work.md", BOARD), ("Other.md", "plain")]);
    let (ws, cx) = open(cx, &fixture);
    emit(&active(&ws, cx), KanbanEvent::MoveToBoard((0, 0)), cx);
    repaint(cx);
    assert_eq!(status(cx, &ws).as_deref(), Some("No other Kanban boards found"));
}

#[gpui::test]
fn a_destination_replaced_during_the_move_keeps_the_source_card(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work.md", BOARD), ("Other.md", BOARD)]);
    let (ws, cx) = open(cx, &fixture);
    emit(&active(&ws, cx), KanbanEvent::MoveToBoard((0, 0)), cx);
    repaint(cx);
    cx.simulate_keystrokes("escape");
    repaint(cx);
    assert_eq!(disk(&fixture, "Work.md"), BOARD);
    emit(&active(&ws, cx), KanbanEvent::MoveToBoard((0, 0)), cx);
    repaint(cx);
    fs::write(fixture.root.join("Other.md"), "plain").unwrap();
    cx.simulate_keystrokes("enter");
    assert_eq!(disk(&fixture, "Other.md"), "plain");
    assert_eq!(disk(&fixture, "Work.md"), BOARD);
    let view = active(&ws, cx);
    cx.read(|app| assert_eq!(view.read(app).board(), &codec::parse(BOARD).unwrap()));
}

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
