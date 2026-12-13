use super::*;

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
