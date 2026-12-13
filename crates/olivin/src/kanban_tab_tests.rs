use std::fs;

use gpui::{TestAppContext, VisualTestContext};
use olivin_kanban::ops;
use olivin_vault::VaultEvent;

use super::*;
use crate::root::Launch;
use crate::ui_tests::{Fixture, click, disk, opening, path, repaint, right_click, row_of, start, workspace};

const BOARD: &str = "---\nkanban-plugin: board\n---\n\n## Todo\n\n- [ ] First\n";

fn open<'a>(cx: &'a mut TestAppContext, fixture: &Fixture) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let (root, cx) = start(cx, fixture, Launch { open: vec!["Work.md".into()], ..opening(fixture) });
    (workspace(cx, &root), cx)
}

fn active(ws: &Entity<Workspace>, cx: &VisualTestContext) -> Entity<KanbanView> {
    cx.read(|app| {
        let ws = ws.read(app);
        let TabKind::Kanban(view) = &ws.tabs.get(ws.active.unwrap()).unwrap().kind else { panic!("expected a board") };
        view.clone()
    })
}

#[gpui::test]
fn board_edits_save_and_invalid_disk_changes_keep_last_good_board(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work.md", BOARD)]);
    let (ws, cx) = open(cx, &fixture);
    let view = active(&ws, cx);
    let rename = |cx: &mut VisualTestContext| {
        cx.update(|_, app| {
            view.update(app, |view, cx| view.edit(cx, |board| ops::rename_lane(board, 0, "Next".into())).unwrap())
        });
        cx.update(|_, app| ws.update(app, |ws, cx| ws.save_all(cx)));
    };
    rename(cx);
    assert!(disk(&fixture, "Work.md").contains("## Next"));
    let reload = |text, cx: &mut VisualTestContext| {
        fs::write(fixture.root.join("Work.md"), text).unwrap();
        cx.update(|_, app| ws.update(app, |ws, cx| ws.apply_events(vec![VaultEvent::Changed(path("Work.md"))], cx)));
    };
    reload(BOARD, cx);
    reload("broken", cx);
    cx.read(|app| assert_eq!(view.read(app).board(), &codec::parse(BOARD).unwrap()));
    rename(cx);
    assert_eq!(disk(&fixture, "Work.md"), "broken");
}

fn emit(view: &Entity<KanbanView>, event: KanbanEvent, cx: &mut VisualTestContext) {
    cx.update(|_, app| view.update(app, |_, cx| cx.emit(event)));
}

#[gpui::test]
fn card_link_is_one_undo_step_in_markdown(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work.md", BOARD)]);
    let (ws, cx) = open(cx, &fixture);
    let view = active(&ws, cx);
    emit(&view, KanbanEvent::CopyCardLink((0, 0)), cx);
    let clipboard = cx.update(|_, app| app.read_from_clipboard().and_then(|item| item.text())).unwrap();
    assert!(clipboard.contains("Work#^"), "{clipboard}");
    emit(&view, KanbanEvent::ShowMarkdown, cx);
    crate::ui_tests::repaint(cx);
    cx.simulate_keystrokes("secondary-z");
    cx.update(|_, app| ws.update(app, |ws, cx| ws.save_all(cx)));
    assert_eq!(disk(&fixture, "Work.md"), BOARD);
}

#[gpui::test]
fn card_note_uses_template_and_replaces_title(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work.md", BOARD), ("Template.md", "# {{title}}")]);
    let (ws, cx) = open(cx, &fixture);
    let view = active(&ws, cx);
    emit(&view, KanbanEvent::SettingsChanged(Map::from_iter([("new-note-template".into(), "Template.md".into())])), cx);
    emit(&view, KanbanEvent::NewNoteFromCard((0, 0)), cx);
    cx.update(|_, app| ws.update(app, |ws, cx| ws.save_all(cx)));
    assert_eq!(disk(&fixture, "First.md"), "# First");
    assert!(disk(&fixture, "Work.md").contains("[[First]]"));
}

#[gpui::test]
fn board_picker_moves_card_between_two_notes(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work.md", BOARD), ("Other.md", &codec::new_board()), ("Plain.md", "plain")]);
    let (ws, cx) = open(cx, &fixture);
    emit(&active(&ws, cx), KanbanEvent::MoveToBoard((0, 0)), cx);
    crate::ui_tests::repaint(cx);
    cx.simulate_keystrokes("enter");
    assert!(disk(&fixture, "Other.md").contains("First"));
    assert!(!disk(&fixture, "Work.md").contains("First"));
}

fn command(cx: &mut VisualTestContext, title: &str) {
    cx.simulate_keystrokes("secondary-p");
    repaint(cx);
    cx.simulate_input(&format!("Kanban: {title}"));
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
}

#[gpui::test]
fn convert_empty_note_toggle_header_and_change_layout(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work.md", "")]);
    let (ws, cx) = open(cx, &fixture);
    command(cx, "Convert empty note to board");
    active(&ws, cx);
    click(cx, "kanban-toggle");
    cx.read(|app| assert!(ws.read(app).active_note().is_some()));
    click(cx, "kanban-toggle");
    let view = active(&ws, cx);
    for (title, format) in [
        ("View as list", BoardFormat::List),
        ("View as table", BoardFormat::Table),
        ("View as board", BoardFormat::Board),
    ] {
        command(cx, title);
        cx.read(|app| assert_eq!(view.read(app).board().format, format));
    }
    command(cx, "Open board settings");
    cx.read(|app| assert!(view.read(app).preferences.is_some()));
}

#[gpui::test]
fn folder_menu_and_command_create_numbered_boards_without_converting_text(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work.md", "not empty"), ("Plans/Idea.md", "Idea")]);
    let (ws, cx) = open(cx, &fixture);
    command(cx, "Convert empty note to board");
    cx.read(|app| assert!(ws.read(app).active_note().is_some()));
    let row = row_of(cx, &ws, "Plans");
    right_click(cx, &row);
    let item = cx.read(|app| {
        ws.read(app).sidebar.read(app).menu_for_test().iter().position(|label| *label == "New board").unwrap()
    });
    click(cx, &format!("menu-item-{item}"));
    assert!(codec::is_board(&disk(&fixture, "Plans/Untitled Kanban.md")));
    command(cx, "New board");
    assert!(codec::is_board(&disk(&fixture, "Plans/Untitled Kanban 1.md")));
}
