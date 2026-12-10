use std::fs;

use gpui::{TestAppContext, VisualTestContext, point, px, size};
use olivin_base_view::{BaseMenu, BaseViewEvent, NotePlace};
use olivin_bases::Files;
use olivin_markdown::PropertyValue;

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
fn records_follow_note_edits_and_file_additions_and_removals(cx: &mut TestAppContext) {
    let note = "---\nscore: 4\n---\n#work [[Target|here]]\n";
    let fixture =
        Fixture::new(&[("Report.base", "views: [{type: table}]\n"), ("Note.md", note), ("Target.md", "target")]);
    let (ws, cx) = open(cx, &fixture, &["Report.base"]);
    cx.run_until_parked();
    cx.read(|app| {
        let records = ws.read(app).base_records.snapshot.as_ref().unwrap();
        let row = records.get(&path("Note.md")).unwrap();
        assert_eq!(row.properties, [("score".into(), PropertyValue::Number(4.))]);
        assert_eq!(row.tags, ["work"]);
        assert_eq!(row.links.first().unwrap().path, Some(path("Target.md")));
        assert_eq!(records.backlinks(&path("Target.md")), [path("Note.md")]);
        assert_eq!(row.size, note.len() as u64);
        assert!(row.modified.is_some());
    });
    fs::write(fixture.root.join("Note.md"), "---\nscore: 9\n---\n[[Target]]\n").unwrap();
    fs::write(fixture.root.join("New.md"), "new").unwrap();
    fs::remove_file(fixture.root.join("Target.md")).unwrap();
    cx.update(|_, app| {
        ws.update(app, |ws, cx| {
            ws.apply_events(
                vec![
                    VaultEvent::Changed(path("Note.md")),
                    VaultEvent::Changed(path("New.md")),
                    VaultEvent::Removed(path("Target.md")),
                ],
                cx,
            )
        })
    });
    cx.run_until_parked();
    cx.read(|app| {
        let records = ws.read(app).base_records.snapshot.as_ref().unwrap();
        let row = records.get(&path("Note.md")).unwrap();
        assert_eq!(row.properties, [("score".into(), PropertyValue::Number(9.))]);
        assert_eq!(row.links.first().unwrap().path, None);
        assert!(records.get(&path("New.md")).is_some());
        assert!(records.get(&path("Target.md")).is_none());
    });
}

#[gpui::test]
fn a_large_base_opens_before_the_rows_are_ready(cx: &mut TestAppContext) {
    let fixture =
        Fixture::new(&[("Report.base", "filters: 'file.ext == \"md\"'\nviews: [{type: table, order: [file.name]}]\n")]);
    for i in 0..2000 {
        fs::write(fixture.root.join(format!("Note {i}.md")), "Small note").unwrap();
    }
    let (ws, cx) = open(cx, &fixture, &[]);
    cx.update(|window, app| {
        ws.update(app, |ws, cx| {
            ws.open_path(&path("Report.base"), window, cx);
            assert!(active_base(ws).result.is_none());
        })
    });
    cx.run_until_parked();
    cx.read(|app| assert_eq!(active_base(ws.read(app)).result.as_ref().unwrap().total, 2000));
}

#[gpui::test]
fn reloading_a_base_keeps_the_view_by_name(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Report.base", "views: [{name: First}, {name: Second}]\n")]);
    let (ws, cx) = open(cx, &fixture, &["Report.base"]);
    fs::write(fixture.root.join("Report.base"), "views: [{name: Other}, {name: First}]\n").unwrap();
    cx.update(|_, app| ws.update(app, |ws, cx| ws.apply_events(vec![VaultEvent::Changed(path("Report.base"))], cx)));
    cx.read(|app| assert_eq!(active_base(ws.read(app)).current().unwrap().name.as_deref(), Some("First")));
}

fn emit(cx: &mut VisualTestContext, view: &Entity<BaseView>, event: BaseViewEvent) {
    cx.update(|_, app| view.update(app, |_, cx| cx.emit(event)));
    repaint(cx);
}

#[gpui::test]
fn layout_events_edit_notes_and_open_them_in_the_requested_tab(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("Folder/Report.base", "views: [{type: table, name: Table}]\n"),
        ("Closed.md", "Closed"),
        ("Open.md", "Open"),
    ]);
    let (ws, cx) = open(cx, &fixture, &["Open.md", "Folder/Report.base"]);
    let (view, editor) = cx.read(|app| {
        let ws = ws.read(app);
        (active_base(ws).view.clone(), ws.open_editor(&path("Open.md")).unwrap().clone())
    });
    for name in ["Closed.md", "Open.md"] {
        emit(
            cx,
            &view,
            BaseViewEvent::SetProperty {
                path: path(name),
                key: "amount".into(),
                value: Some(PropertyValue::Number(12.)),
            },
        );
    }
    assert!(disk(&fixture, "Closed.md").contains("amount: 12"));
    cx.read(|app| assert!(editor.read(app).text().contains("amount: 12")));
    emit(cx, &view, BaseViewEvent::MoveFile { path: path("Closed.md"), folder: Some(path("Folder")) });
    assert!(!fixture.root.join("Closed.md").exists());
    assert!(fixture.root.join("Folder/Closed.md").exists());
    emit(
        cx,
        &view,
        BaseViewEvent::NewNote {
            properties: vec![("amount".into(), PropertyValue::Number(7.))],
            place: NotePlace::Host,
        },
    );
    assert!(disk(&fixture, "Folder/Untitled.md").contains("amount: 7"));
    emit(cx, &view, BaseViewEvent::OpenLink { target: "Closed".into(), from: path("Folder/Report.base") });
    assert!(titles(cx, &ws).iter().any(|title| title == "Closed"));
    emit(cx, &view, BaseViewEvent::Open { path: path("Open.md"), new_tab: true });
    assert_eq!(titles(cx, &ws).iter().filter(|title| *title == "Open").count(), 2);
    emit(cx, &view, BaseViewEvent::Open { path: path("Folder/Untitled.md"), new_tab: false });
    assert!(!titles(cx, &ws).iter().any(|title| title == "Report"));
}

#[gpui::test]
fn layout_view_change_and_context_actions_save(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("Report.base", "views: [{type: table, name: Table, order: [file.name]}]\n"),
        ("Note.md", "Note"),
    ]);
    let (ws, cx) = open(cx, &fixture, &["Report.base"]);
    let (view, mut layout) = cx.read(|app| {
        let base = active_base(ws.read(app));
        (base.view.clone(), base.current().unwrap().clone())
    });
    layout.set_option_text("rowHeight", "tall");
    emit(cx, &view, BaseViewEvent::ViewChanged(layout));
    assert!(disk(&fixture, "Report.base").contains("rowHeight: tall"));
    let position = point(px(420.), px(130.));
    emit(cx, &view, BaseViewEvent::Menu { menu: BaseMenu::Column("file.name".into()), position });
    click(cx, "base-column-asc");
    assert!(disk(&fixture, "Report.base").contains("direction: ASC"));
    emit(cx, &view, BaseViewEvent::Menu { menu: BaseMenu::Summary("file.name".into()), position });
    click(cx, "base-summary-4");
    assert!(disk(&fixture, "Report.base").contains("file.name: Sum"));
    emit(cx, &view, BaseViewEvent::Menu { menu: BaseMenu::Files(vec![path("Note.md")]), position });
    click(cx, "base-file-open-0-true");
    assert_eq!(titles(cx, &ws), ["Report", "Note"]);
}
