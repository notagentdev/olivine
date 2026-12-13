use std::fs;

use gpui::{TestAppContext, VisualTestContext};
use olivin_vault::VaultEvent;

use super::*;
use crate::root::Launch;
use crate::ui_tests::{Fixture, click, disk, opening, path, repaint, start, workspace};

const BOARD: &str = "---\nkanban-plugin: board\n---\n\n## Todo\n\n- [ ] First ^first\n";

fn open<'a>(cx: &'a mut TestAppContext, fixture: &Fixture) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let (root, cx) = start(cx, fixture, Launch { open: vec!["Host.md".into()], ..opening(fixture) });
    repaint(cx);
    (workspace(cx, &root), cx)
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
    cx.read(|app| assert!(matches!(ws.read(app).embeds_trace.as_slice(), [(_, Embed::View(host)), (_, Embed::Note { .. }), (_, Embed::Note { .. })] if host.height == px(360.))));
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
