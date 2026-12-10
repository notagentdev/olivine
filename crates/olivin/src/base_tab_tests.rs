use std::fs;

use gpui::{TestAppContext, VisualTestContext, px, size};

use super::*;
use crate::root::Launch;
use crate::ui_tests::{Fixture, bounds, click, disk, opening, path, repaint, start, titles, workspace};

fn open<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    files: &[&str],
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: files.iter().map(|name| (*name).into()).collect(), ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    cx.simulate_resize(size(px(1500.), px(800.)));
    repaint(cx);
    (workspace(cx, &root), cx)
}

fn active_base(ws: &Workspace) -> &BaseTab {
    let tab = ws.tabs.get(ws.active.expect("active tab")).expect("tab");
    let TabKind::Base(base) = &tab.kind else { panic!("expected a base") };
    base
}

#[gpui::test]
fn invalid_base_is_not_written_and_recovers_on_disk_change(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Broken.base", "views: [wrong]\n")]);
    let (ws, cx) = open(cx, &fixture, &["Broken.base"]);
    assert_eq!(titles(cx, &ws), ["Broken"]);
    assert_eq!(tab_icon(&Target::File(path("Broken.base"))), Some(IconName::Table));
    bounds(cx, "base-error");
    cx.read(|app| assert!(active_base(ws.read(app)).file.as_ref().unwrap_err().contains("views[0]")));
    cx.update(|_, app| ws.update(app, |ws, cx| ws.save_all(cx)));
    assert_eq!(disk(&fixture, "Broken.base"), "views: [wrong]\n");

    fs::write(fixture.root.join("Broken.base"), "").unwrap();
    cx.update(|_, app| ws.update(app, |ws, cx| ws.apply_events(vec![VaultEvent::Changed(path("Broken.base"))], cx)));
    repaint(cx);
    bounds(cx, "base-no-view");
    click(cx, "base-add-view");
    let saved = BaseFile::parse(&disk(&fixture, "Broken.base")).unwrap();
    assert_eq!(saved.views.first().unwrap().name.as_deref(), Some("Table"));
    cx.read(|app| assert_eq!(active_base(ws.read(app)).file.as_ref().unwrap(), &saved));
}

#[gpui::test]
fn reloading_a_base_keeps_the_view_by_name(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Report.base", "views: [{name: First}, {name: Second}]\n")]);
    let (ws, cx) = open(cx, &fixture, &["Report.base"]);
    fs::write(fixture.root.join("Report.base"), "views: [{name: Other}, {name: First}]\n").unwrap();
    cx.update(|_, app| ws.update(app, |ws, cx| ws.apply_events(vec![VaultEvent::Changed(path("Report.base"))], cx)));
    cx.read(|app| assert_eq!(active_base(ws.read(app)).current().unwrap().name.as_deref(), Some("First")));
}
