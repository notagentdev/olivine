use std::fs;
use std::sync::Arc;

use gpui::{TestAppContext, VisualTestContext, point, px, size};
use olivin_base_view::{BaseMenu, BaseViewEvent, NotePlace};
use olivin_bases::Files;
use olivin_bases::expr::Value;
use olivin_bases::model::{Direction, Filter};
use olivin_markdown::PropertyValue;

use super::*;
use crate::root::Launch;
use crate::ui_tests::{
    Fixture, advance, apply, bounds, click, disk, opening, path, repaint, right_click, row_of, start, titles, workspace,
};

#[cfg(test)]
#[path = "base_config_tests.rs"]
mod base_config_tests;
#[cfg(test)]
#[path = "base_events_tests.rs"]
mod base_events_tests;
#[cfg(test)]
#[path = "base_filters_tests.rs"]
mod base_filters_tests;
#[cfg(test)]
#[path = "base_menus_tests.rs"]
mod base_menus_tests;
#[cfg(test)]
#[path = "base_properties_tests.rs"]
mod base_properties_tests;
#[cfg(test)]
#[path = "base_records_tests.rs"]
mod base_records_tests;
#[cfg(test)]
#[path = "base_toolbar_tests.rs"]
mod base_toolbar_tests;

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

#[gpui::test]
fn a_second_base_copy_keeps_the_loaded_version_even_when_the_file_disappears(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Report.base", "views: [{type: table}]")]);
    let (ws, cx) = open(cx, &fixture, &["Report.base"]);
    fs::remove_file(fixture.root.join("Report.base")).unwrap();
    ws.update(cx, |ws, cx| {
        let (TabKind::Base(copy), save) = ws.build_base(&path("Report.base"), cx) else { panic!() };
        assert!(copy.file.is_ok());
        assert!(save.base.is_some());
        let (TabKind::Base(missing), save) = ws.build_base(&path("gone.base"), cx) else { panic!() };
        assert!(missing.file.is_err());
        assert!(save.base.is_none());
    });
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
    let fixture = Fixture::new(&[
        ("Report.base", "views: [{type: table, order: [note.score, file.tags, file.links, file.size, file.mtime]}]\n"),
        ("Note.md", note),
        ("Target.md", "target"),
    ]);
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
        let cells = &result_row(ws.read(app), "Note.md").unwrap().cells;
        assert_eq!(cells[0].display(), "4");
        assert_eq!(cells[1].display(), "work");
        assert!(matches!(&cells[2], Value::List(links) if matches!(&links[0], Value::Link(link) if link.path == Some(path("Target.md")))));
        assert_eq!(cells[3].display(), note.len().to_string());
        assert!(matches!(cells[4], Value::Date(_)));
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
        assert_eq!(result_row(ws.read(app), "Note.md").unwrap().cells[0].display(), "9");
        assert!(result_row(ws.read(app), "New.md").is_some());
        assert!(result_row(ws.read(app), "Target.md").is_none());
    });
}

#[gpui::test]
fn a_closed_base_does_not_pin_the_session_index_or_rebuild_on_edits(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Report.base", "views: [{type: table, order: [file.name]}]"), ("Note.md", "note")]);
    let (ws, cx) = open(cx, &fixture, &["Report.base"]);
    cx.run_until_parked();
    cx.read(|app| {
        let ws = ws.read(app);
        assert!(ws.base_records.snapshot.is_some());
        let index = ws.session.link_snapshot();
        assert_eq!(Arc::strong_count(&index), 2, "only the session and this test hold the index");
    });

    click(cx, "tab-0-close");
    assert!(!titles(cx, &ws).iter().any(|title| title == "Report"));
    fs::write(fixture.root.join("New.md"), "new").unwrap();
    apply(cx, &ws, vec![VaultEvent::Changed(path("New.md"))]);
    cx.read(|app| assert!(ws.read(app).base_records.snapshot.is_none()));

    cx.update(|window, app| ws.update(app, |ws, cx| ws.open_path(&path("Report.base"), window, cx)));
    cx.run_until_parked();
    cx.read(|app| assert!(result_row(ws.read(app), "New.md").is_some()));
}

fn result_row<'a>(ws: &'a Workspace, name: &str) -> Option<&'a olivin_bases::query::Row> {
    active_base(ws).result.as_ref()?.groups.iter().flat_map(|group| &group.rows).find(|row| row.path == path(name))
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

fn keys(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

fn replace_text(cx: &mut VisualTestContext, field: &str, text: &str) {
    click(cx, field);
    keys(cx, "secondary-a");
    cx.simulate_input(text);
    repaint(cx);
}

fn saved_base(fixture: &Fixture) -> BaseFile {
    BaseFile::parse(&disk(fixture, "Report.base")).unwrap()
}

#[gpui::test]
fn toolbar_edits_the_view_list_and_layout_settings(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Report.base", "views: [{type: table, name: Table}]\n")]);
    let (ws, cx) = open(cx, &fixture, &["Report.base"]);
    click(cx, "base-toolbar-views");
    click(cx, "base-option-rowHeight-medium");
    assert_eq!(saved_base(&fixture).views[0].option_text("rowHeight"), Some("medium"));
    click(cx, "base-views-add");
    assert_eq!(saved_base(&fixture).views[1].name.as_deref(), Some("Table 1"));
    click(cx, "base-view-rename-1");
    replace_text(cx, "base-form-value", "People");
    click(cx, "base-form-save");
    assert_eq!(saved_base(&fixture).views[1].name.as_deref(), Some("People"));
    click(cx, "base-view-copy-1");
    assert_eq!(saved_base(&fixture).views[2].name.as_deref(), Some("People 1"));
    click(cx, "base-view-delete-2");
    assert_eq!(saved_base(&fixture).views.len(), 2);
    click(cx, "base-view-0");
    cx.read(|app| assert_eq!(active_base(ws.read(app)).shown, 0));
    click(cx, "base-layout-cards");
    click(cx, "base-option-cardSize");
    replace_text(cx, "base-form-value", "220");
    click(cx, "base-form-save");
    assert_eq!(saved_base(&fixture).views[0].option_number("cardSize"), Some(220.));
    click(cx, "base-layout-list");
    click(cx, "base-option-markers-number");
    assert_eq!(saved_base(&fixture).views[0].option_text("markers"), Some("number"));
    click(cx, "base-layout-kanban");
    click(cx, "base-option-columnWidth");
    replace_text(cx, "base-form-value", "280");
    click(cx, "base-form-save");
    let base = saved_base(&fixture);
    assert_eq!(base.views[0].kind.as_deref(), Some("kanban"));
    assert_eq!(base.views[0].option_number("columnWidth"), Some(280.));
}

#[gpui::test]
fn toolbar_limits_copies_exports_searches_and_creates(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("Report.base", "filters: 'file.ext == \"md\"'\nviews: [{type: table, name: Names, order: [file.name]}]\n"),
        ("Alpha.md", "Alpha"),
        ("Beta, note.md", "Beta"),
    ]);
    let (ws, cx) = open(cx, &fixture, &["Report.base"]);
    click(cx, "base-toolbar-results");
    click(cx, "base-results-limit");
    replace_text(cx, "base-form-value", "2");
    click(cx, "base-form-save");
    assert_eq!(saved_base(&fixture).views[0].limit, Some(2));
    click(cx, "base-results-copy");
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()).as_deref(),
        Some("file.name\nAlpha.md\nBeta, note.md\n")
    );
    for _ in 0..2 {
        click(cx, "base-toolbar-results");
        click(cx, "base-results-export");
    }
    assert_eq!(disk(&fixture, "Report - Names.csv"), "file.name\nAlpha.md\n\"Beta, note.md\"\n");
    assert!(fixture.root.join("Report - Names 1.csv").exists());
    click(cx, "base-toolbar-search");
    bounds(cx, "base-search-field");
    cx.simulate_input("Beta");
    repaint(cx);
    advance(cx, 149);
    cx.read(|app| assert_eq!(active_base(ws.read(app)).result.as_ref().unwrap().total, 2));
    advance(cx, 1);
    cx.read(|app| assert_eq!(active_base(ws.read(app)).result.as_ref().unwrap().total, 1));
    replace_text(cx, "base-search-field", "");
    keys(cx, "backspace escape");
    bounds(cx, "base-toolbar-search");
    click(cx, "base-toolbar-new");
    assert_eq!(titles(cx, &ws), ["Report", "Untitled"]);
    assert!(fixture.root.join("Untitled.md").exists());
}

#[gpui::test]
fn toolbar_sorts_and_manually_shows_and_orders_groups(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("Report.base", "filters: 'file.ext == \"md\"'\nviews: [{type: table, order: [file.name]}]\n"),
        ("Alpha.md", "---\nteam: Alpha\n---\n"),
        ("Beta.md", "---\nteam: Beta\n---\n"),
    ]);
    let (ws, cx) = open(cx, &fixture, &["Report.base"]);
    click(cx, "base-toolbar-sort");
    click(cx, "base-sort-add");
    click(cx, "base-pick-file.name");
    click(cx, "base-sort-add");
    click(cx, "base-pick-note.team");
    click(cx, "base-sort-turn-1");
    click(cx, "base-sort-up-1");
    let saved = saved_base(&fixture);
    assert_eq!(saved.views[0].sort[0].property, "note.team");
    assert_eq!(saved.views[0].sort[0].direction, Direction::Desc);
    click(cx, "base-sort-remove-0");
    assert_eq!(saved_base(&fixture).views[0].sort.len(), 1);
    keys(cx, "escape");
    click(cx, "base-toolbar-group");
    click(cx, "base-group-property");
    click(cx, "base-pick-note.team");
    click(cx, "base-group-direction");
    click(cx, "base-group-manual");
    let saved = saved_base(&fixture);
    assert_eq!(saved.views[0].group_by.as_ref().unwrap().direction, Direction::Desc);
    assert_eq!(saved.views[0].group_order, Some(vec![Some("Beta".into()), Some("Alpha".into())]));
    click(cx, "base-group-down-0");
    click(cx, "base-group-toggle-1");
    assert_eq!(saved_base(&fixture).views[0].group_order, Some(vec![Some("Alpha".into())]));
    cx.read(|app| assert_eq!(active_base(ws.read(app)).result.as_ref().unwrap().groups.len(), 1));
    click(cx, "base-group-hide");
    assert_eq!(saved_base(&fixture).views[0].group_order, Some(vec![]));
    click(cx, "base-group-show");
    assert_eq!(saved_base(&fixture).views[0].group_order.as_ref().unwrap().len(), 2);
}

#[gpui::test]
fn toolbar_edits_filter_trees_and_keeps_invalid_expressions(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Report.base", "views: [{type: table}]\n"), ("Note.md", "Note")]);
    let (ws, cx) = open(cx, &fixture, &["Report.base"]);
    click(cx, "base-toolbar-filter");
    click(cx, "base-filter-add-all");
    replace_text(cx, "base-filter-expression-all-0", "file.ext == \"md\"");
    assert_eq!(saved_base(&fixture).filters, Some(Filter::And(vec![Filter::Expr("file.ext == \"md\"".into())])));
    click(cx, "base-filter-conjunction-all");
    assert!(matches!(saved_base(&fixture).filters, Some(Filter::Or(_))));
    click(cx, "base-filter-conjunction-all");
    assert!(matches!(saved_base(&fixture).filters, Some(Filter::Not(_))));
    click(cx, "base-filter-conjunction-all");
    assert!(matches!(saved_base(&fixture).filters, Some(Filter::And(_))));
    click(cx, "base-filter-group-view");
    click(cx, "base-filter-add-view-0");
    replace_text(cx, "base-filter-expression-view-0-0", "file.");
    assert_eq!(
        saved_base(&fixture).views[0].filters,
        Some(Filter::And(vec![Filter::And(vec![Filter::Expr("file.".into())])]))
    );
    cx.read(|app| assert_eq!(active_base(ws.read(app)).result.as_ref().unwrap().problems.len(), 1));
    click(cx, "base-filter-remove-view-0");
    assert_eq!(saved_base(&fixture).views[0].filters, Some(Filter::And(vec![])));
}

#[gpui::test]
fn toolbar_changes_properties_formulas_and_headers(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("Report.base", "views: [{type: table, order: [file.name]}]\n"),
        ("Alpha.md", "---\nteam: Alpha\n---\n"),
    ]);
    let (_, cx) = open(cx, &fixture, &["Report.base"]);
    click(cx, "base-toolbar-properties");
    click(cx, "base-property-toggle-note.team");
    click(cx, "base-property-up-1");
    assert_eq!(saved_base(&fixture).views[0].order, ["note.team", "file.name"]);
    click(cx, "base-property-toggle-file.name");
    assert_eq!(saved_base(&fixture).views[0].order, ["note.team"]);
    click(cx, "base-property-header-note.team");
    replace_text(cx, "base-header-name", "Group");
    click(cx, "base-header-save");
    assert_eq!(saved_base(&fixture).display_name("note.team"), Some("Group"));
    click(cx, "base-toolbar-properties");
    click(cx, "base-property-add-formula");
    replace_text(cx, "base-form-value", "Double");
    replace_text(cx, "base-form-expression", "2 * 4");
    click(cx, "base-form-save");
    assert_eq!(saved_base(&fixture).formula("Double"), Some("2 * 4"));
    replace_text(cx, "base-property-search", "Double");
    click(cx, "base-formula-edit-formula.Double");
    replace_text(cx, "base-form-value", "Triple");
    replace_text(cx, "base-form-expression", "3 * 4");
    click(cx, "base-form-save");
    assert_eq!(saved_base(&fixture).formula("Triple"), Some("3 * 4"));
    replace_text(cx, "base-property-search", "Triple");
    click(cx, "base-formula-delete-formula.Triple");
    assert_eq!(saved_base(&fixture).formula("Triple"), None);
}

fn command(cx: &mut VisualTestContext, title: &str) {
    keys(cx, "secondary-p");
    cx.simulate_input(title);
    repaint(cx);
    keys(cx, "enter");
}

#[gpui::test]
fn commands_create_numbered_bases_and_the_folder_menu_creates_one_inside(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Work/Note.md", "Note"), ("Plans/Idea.md", "Idea")]);
    let (ws, cx) = open(cx, &fixture, &["Work/Note.md"]);
    command(cx, "Bases: Add view");
    assert_eq!(titles(cx, &ws), ["Note"]);
    for i in ["Untitled", "Untitled 1"] {
        command(cx, "Bases: Create new base");
        let file = BaseFile::parse(&disk(&fixture, &format!("Work/{i}.base"))).unwrap();
        assert_eq!(file.views.len(), 1);
        assert_eq!(file.views[0].kind.as_deref(), Some("table"));
    }
    command(cx, "Bases: Add view");
    assert_eq!(BaseFile::parse(&disk(&fixture, "Work/Untitled 1.base")).unwrap().views.len(), 2);
    assert_eq!(titles(cx, &ws), ["Note", "Untitled", "Untitled 1"]);
    let row = row_of(cx, &ws, "Plans");
    right_click(cx, &row);
    let item = cx.read(|app| {
        let labels = ws.read(app).sidebar.read(app).menu_for_test();
        labels.iter().position(|label| *label == "New base").unwrap()
    });
    click(cx, &format!("menu-item-{item}"));
    assert!(fixture.root.join("Plans").join("Untitled.base").is_file());
}

#[gpui::test]
fn a_saved_layout_restores_a_base_without_loading_its_rows_until_selected(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Note.md", "Note"), ("Report.base", "views: [{type: table}]")]);
    let (ws, view) = open(cx, &fixture, &["Note.md", "Report.base"]);
    click(view, "tab-0-label");
    advance(view, 1000);
    assert_eq!(titles(view, &ws), ["Note", "Report"]);
    let (restored, view) = open(cx, &fixture, &[]);
    assert_eq!(titles(view, &restored), ["Note", "Report"]);
    assert_eq!(restored.read_with(view, |ws, _| ws.view_titles_for_test()), ["Note"]);
    click(view, "tab-1-label");
    view.read(|app| assert!(active_base(restored.read(app)).result.is_some()));
}

#[gpui::test]
fn base_toolbar_and_layout_menus_cover_the_native_content(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Report.base", "views: [{type: table, order: [file.name]}]")]);
    let (ws, cx) = open(cx, &fixture, &["Report.base"]);
    assert!(!cx.read(|app| ws.read(app).content_covered(app)));
    click(cx, "base-toolbar-views");
    assert!(cx.read(|app| ws.read(app).content_covered(app)));
    keys(cx, "escape");
    assert!(!cx.read(|app| ws.read(app).content_covered(app)));
    let view = cx.read(|app| active_base(ws.read(app)).view.clone());
    emit(
        cx,
        &view,
        BaseViewEvent::Menu { menu: BaseMenu::Column("file.name".into()), position: point(px(420.), px(130.)) },
    );
    assert!(cx.read(|app| ws.read(app).content_covered(app)));
    keys(cx, "escape");
    assert!(!cx.read(|app| ws.read(app).content_covered(app)));
}

#[gpui::test]
fn base_urls_follow_the_web_viewer_link_setting(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Report.base", "views: [{type: table}]")]);
    let (ws, cx) = open(cx, &fixture, &["Report.base"]);
    let settings = fixture.dir.path().join("settings.json");
    ws.update(cx, |ws, cx| ws.set_settings_file(settings, cx));
    keys(cx, "secondary-,");
    click(cx, "settings-section-files");
    crate::settings_view_tests::reveal(cx, "settings-web-viewer-links");
    click(cx, "settings-web-viewer-links");
    click(cx, "settings-close");
    let view = cx.read(|app| active_base(ws.read(app)).view.clone());
    emit(cx, &view, BaseViewEvent::OpenUrl("https://example.com".into()));
    assert_eq!(titles(cx, &ws), ["Report", "example.com"]);
}
