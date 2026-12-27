use std::fs;

use gpui::{TestAppContext, VisualTestContext};
use olivin_vault::VaultEvent;

use super::*;
use crate::root::Launch;
use crate::ui_tests::{Fixture, active_path, bounds, click, disk, drag, opening, path, repaint, start, workspace};

#[gpui::test]
fn query_board_opens_a_line_and_drag_changes_only_its_status_in_one_step(cx: &mut TestAppContext) {
    let host = "Host\n\n```kanban\nnot done\n```\n";
    let tasks = "Title\n- [ ] First\n- [x] Done\n";
    let fixture = Fixture::new(&[("Host.md", host), ("Tasks.md", tasks)]);
    let (ws, cx) = open(cx, &fixture);
    let card = "query-card-Tasks.md-1";
    assert!(cx.debug_bounds("query-card-Tasks.md-2").is_none());
    click(cx, card);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Tasks.md"));
    let editor = cx.read(|app| ws.read(app).open_editor(&path("Tasks.md")).unwrap().clone());
    cx.read(|app| assert_eq!(editor.read(app).selection().start, "Title\n- [ ] ".len()));
    cx.update(|window, app| ws.update(app, |ws, cx| ws.open_path(&path("Host.md"), window, cx)));
    repaint(cx);
    let from = bounds(cx, card).center();
    let to = bounds(cx, "query-lane-InProgress").center();
    drag(cx, from, to);
    cx.read(|app| assert_eq!(editor.read(app).text(), tasks.replace("[ ]", "[/]")));
    click(cx, card);
    cx.simulate_keystrokes("secondary-z");
    repaint(cx);
    cx.read(|app| assert_eq!(editor.read(app).text(), tasks));
    assert_eq!(disk(&fixture, "Host.md"), host);
}

const BOARD: &str = "---\nkanban-plugin: board\n---\n\n## Todo\n\n- [ ] First ^first\n";

fn open<'a>(cx: &'a mut TestAppContext, fixture: &Fixture) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let (root, cx) = start(cx, fixture, Launch { open: vec!["Host.md".into()], ..opening(fixture) });
    repaint(cx);
    (workspace(cx, &root), cx)
}

fn embedded(ws: &Entity<Workspace>, cx: &VisualTestContext) -> Entity<KanbanView> {
    cx.read(|app| {
        let Embed::View(host) = &ws.read(app).embeds_trace[0].1 else { panic!("expected a board") };
        host.view.clone().downcast::<KanbanView>().ok().unwrap()
    })
}

#[gpui::test]
fn an_embedded_board_routes_links_and_source_commands_to_the_right_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work.md", BOARD), ("Host.md", "Host\n\n![[Work]]\n"), ("Target.md", "body")]);
    let (ws, cx) = open(cx, &fixture);
    let view = embedded(&ws, cx);
    view.update(cx, |_, cx| cx.emit(KanbanEvent::OpenLink { target: "Target".into(), new_tab: true }));
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Target.md"));
    view.update(cx, |_, cx| cx.emit(KanbanEvent::ShowMarkdown));
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Work.md"));
    assert!(cx.read(|app| ws.read(app).note_for_test().is_some()));
}

#[gpui::test]
fn embedded_settings_update_the_open_board_and_not_the_host(cx: &mut TestAppContext) {
    let host = "Host\n\n![[Work]]\n";
    let fixture = Fixture::new(&[("Work.md", BOARD), ("Host.md", host)]);
    let (root, cx) =
        start(cx, &fixture, Launch { open: vec!["Work.md".into(), "Host.md".into()], ..opening(&fixture) });
    let ws = workspace(cx, &root);
    repaint(cx);
    let settings = serde_json::Map::from_iter([("new-note-template".into(), "Template.md".into())]);
    embedded(&ws, cx).update(cx, |_, cx| cx.emit(KanbanEvent::SettingsChanged(settings)));
    repaint(cx);
    ws.update(cx, |ws, cx| ws.save_all(cx));
    let board = codec::parse(&disk(&fixture, "Work.md")).unwrap();
    assert_eq!(board.settings["new-note-template"], "Template.md");
    assert_eq!(disk(&fixture, "Host.md"), host);
}

#[gpui::test]
fn invalid_board_query_displays_a_diagnostic_instead_of_cards(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Host.md", "Host\n\n```kanban\nnot a valid filter\n```\n")]);
    let (ws, cx) = open(cx, &fixture);
    ws.update(cx, |ws, cx| {
        let board = ws.tasks.query_board("not a valid filter", None, cx).downcast::<QueryBoard>().ok().unwrap();
        let board = board.read(cx);
        assert!(board.lanes.is_empty());
        assert!(!board.error.as_deref().unwrap().is_empty());
    });
}

#[gpui::test]
fn stale_board_embed_cannot_overwrite_a_disk_edit(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work.md", BOARD), ("Host.md", "Host\n\n![[Work]]\n")]);
    let (ws, cx) = open(cx, &fixture);
    fs::write(fixture.root.join("Work.md"), "not a board").unwrap();
    click(cx, "collapse-0");
    cx.update(|_, app| ws.update(app, |ws, cx| ws.save_all(cx)));
    assert_eq!(disk(&fixture, "Work.md"), "not a board");
}

#[gpui::test]
fn whole_board_is_live_but_sections_stay_markdown(cx: &mut TestAppContext) {
    let fixture =
        Fixture::new(&[("Work.md", BOARD), ("Host.md", "Host\n\n![[Work]]\n\n![[Work#Todo]]\n\n![[Work#^first]]\n")]);
    let (ws, cx) = open(cx, &fixture);
    cx.read(|app| assert!(matches!(ws.read(app).embeds_trace.as_slice(), [(_, Embed::View(host)), (_, Embed::Note { .. }), (_, Embed::Note { .. })] if host.fit.is_some())));
    click(cx, "collapse-0");
    cx.update(|_, app| ws.update(app, |ws, cx| ws.save_all(cx)));
    let saved = codec::parse(&disk(&fixture, "Work.md")).unwrap();
    assert!(olivin_kanban::ops::collapsed(&saved, 0).unwrap());
    fs::write(fixture.root.join("Work.md"), BOARD.replace("First", "Second")).unwrap();
    cx.update(|_, app| ws.update(app, |ws, cx| ws.apply_events(vec![VaultEvent::Changed(path("Work.md"))], cx)));
    repaint(cx);
    click(cx, "collapse-0");
    cx.update(|_, app| ws.update(app, |ws, cx| ws.save_all(cx)));
    let text = disk(&fixture, "Work.md");
    assert!(text.contains("Second"));
    assert!(olivin_kanban::ops::collapsed(&codec::parse(&text).unwrap(), 0).unwrap());
}

#[gpui::test]
fn typing_in_an_embed_of_an_open_board_edits_the_board(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work.md", BOARD), ("Host.md", "![[Work#^first]]\n")]);
    let (ws, cx) = open(cx, &fixture);
    for name in ["Work.md", "Host.md"] {
        ws.update_in(cx, |ws, window, cx| ws.open_path(&path(name), window, cx));
        repaint(cx);
    }
    let host = cx.read(|app| ws.read(app).open_editor(&path("Host.md")).unwrap().clone());
    let link = cx.read(|app| host.read(app).embeds().remove(0));
    for typed in ["- [ ] Firsta", "- [ ] Firstab", "- [ ] Fi"] {
        host.update(cx, |_, cx| {
            cx.emit(olivin_editor::EditorEvent::EmbedEdited { link: link.clone(), text: typed.into() })
        });
        repaint(cx);
        let memory = cx.read(|app| ws.read(app).note_memory(&path("Work.md"), app).unwrap().to_owned());
        assert_eq!(memory, BOARD.replace("- [ ] First", typed));
    }
    cx.update(|_, app| ws.update(app, |ws, cx| ws.save_all(cx)));
    assert_eq!(disk(&fixture, "Work.md"), BOARD.replace("- [ ] First", "- [ ] Fi"));
}

#[gpui::test]
fn a_board_in_a_note_is_as_high_as_its_content(cx: &mut TestAppContext) {
    let cards: String = (0..60).map(|n| format!("- [ ] Card {n}\n")).collect();
    let board = format!("---\n\nkanban-plugin: board\n\n---\n\n## Todo\n\n{cards}\n");
    for (host, last) in [("![[Work]]", "card-0-59"), ("```kanban\nnot done\n```", "query-card-Tasks.md-59")] {
        let host = format!("Host\n\n{host}\n");
        let fixture = Fixture::new(&[("Work.md", &board), ("Tasks.md", &cards), ("Host.md", &host)]);
        let (_, cx) = open(cx, &fixture);
        cx.simulate_resize(gpui::size(px(1000.), px(6000.)));
        for _ in 0..3 {
            repaint(cx);
        }
        let last = bounds(cx, last);
        let lane = cx.debug_bounds("lane-0").or_else(|| cx.debug_bounds("query-lane-Todo")).unwrap();
        assert!(last.size.height > px(10.) && last.bottom() <= lane.bottom(), "{last:?} in {lane:?}");
        assert!(lane.size.height > px(1000.), "{lane:?}");
    }
}
