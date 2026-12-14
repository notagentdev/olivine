use super::*;

#[gpui::test]
fn the_board_toggle_disappears_when_source_becomes_plain_markdown(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work.md", BOARD)]);
    let (ws, cx) = open(cx, &fixture);
    emit(&active(&ws, cx), KanbanEvent::ShowMarkdown, cx);
    repaint(cx);
    let toggle_shown = |cx: &mut VisualTestContext| {
        ws.update(cx, |w, cx| w.kanban_header_button(w.tabs.get(w.active.unwrap()), cx).is_some())
    };
    assert!(toggle_shown(cx));
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("普通のノート");
    repaint(cx);
    assert_eq!(crate::ui_tests::text(cx, &ws).as_deref(), Some("普通のノート"));
    assert!(!toggle_shown(cx));
}

#[gpui::test]
fn new_board_without_a_folder_uses_the_vault_root(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work.md", "plain")]);
    let (ws, cx) = open(cx, &fixture);
    command(cx, "New board");
    assert_eq!(disk(&fixture, "Untitled Kanban.md"), codec::new_board());
    active(&ws, cx);
}

#[gpui::test]
fn source_undo_history_survives_a_board_round_trip(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work.md", BOARD)]);
    let (ws, cx) = open(cx, &fixture);
    click(cx, "kanban-toggle");
    let changed = BOARD.replace("First", "春");
    cx.update(|_, app| app.write_to_clipboard(gpui::ClipboardItem::new_string(changed.clone())));
    cx.simulate_keystrokes("secondary-a secondary-v");
    repaint(cx);
    click(cx, "kanban-toggle");
    active(&ws, cx);
    cx.update(|_, app| ws.update(app, |ws, cx| ws.save_all(cx)));
    assert_eq!(disk(&fixture, "Work.md"), changed);
    click(cx, "kanban-toggle");
    cx.simulate_keystrokes("secondary-z");
    cx.update(|_, app| ws.update(app, |ws, cx| ws.save_all(cx)));
    assert_eq!(disk(&fixture, "Work.md"), BOARD);
}
