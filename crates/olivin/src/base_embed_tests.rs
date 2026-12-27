use std::fs;

use gpui::{TestAppContext, VisualTestContext, point, size};

use super::*;
use crate::root::Launch;
use crate::ui_tests::{
    Fixture, active_path, advance, apply, bounds, click, disk, drag, opening, path, repaint, start, titles, workspace,
};

fn open<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    files: &[&str],
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: files.iter().map(|name| (*name).into()).collect(), ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    cx.simulate_resize(size(px(1500.), px(900.)));
    repaint(cx);
    (workspace(cx, &root), cx)
}

fn editor(ws: &Entity<Workspace>, cx: &VisualTestContext, name: &str) -> Entity<Editor> {
    cx.read(|app| ws.read(app).open_editor(&path(name)).unwrap().clone())
}

fn hosted<'a>(ws: &'a Workspace, note: &str) -> &'a HostedBase {
    ws.tabs.iter().find(|tab| tab.path() == Some(&path(note))).unwrap().note_bases.iter().next().unwrap()
}

fn rows(cx: &VisualTestContext, ws: &Entity<Workspace>, host: &str) -> Vec<String> {
    cx.read(|app| {
        hosted(ws.read(app), host)
            .base
            .result
            .as_ref()
            .unwrap()
            .groups
            .iter()
            .flat_map(|group| &group.rows)
            .map(|row| row.path.to_string())
            .collect()
    })
}

fn activate(cx: &mut VisualTestContext, ws: &Entity<Workspace>, name: &str) {
    cx.update(|window, app| ws.update(app, |ws, cx| ws.open_path(&path(name), window, cx)));
    repaint(cx);
}

#[gpui::test]
fn removing_the_last_embed_releases_base_records(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("X.base", SINGLE_VIEW), ("Host.md", "Host\n\n![[X.base]]\n"), ("Task.md", "Task")]);
    let (ws, cx) = open(cx, &fixture, &["Host.md"]);
    assert_eq!(rows(cx, &ws, "Host.md"), ["Task.md"]);
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("Host without an embed");
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Host.md"));
    cx.read(|app| assert!(ws.read(app).base_records.snapshot.is_none()));
}

const TWO_VIEWS: &str = "views:\n  - {type: table, name: Letters, filters: 'file.name == \"Alpha.md\"', order: [file.name]}\n  - {type: table, name: Numbers, filters: 'file.name == \"Beta.md\"', order: [file.name]}\n";

#[gpui::test]
fn wikilinks_show_the_first_or_named_view_and_a_missing_name_has_a_diagnostic(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("X.base", TWO_VIEWS),
        ("Alpha.md", "Alpha"),
        ("Beta.md", "Beta"),
        ("First.md", "First\n\n![[X.base]]\n"),
        ("Named.md", "Named\n\n![[X.base#Numbers]]\n"),
        ("Missing.md", "Missing\n\n![[X.base#Unknown]]\n"),
    ]);
    let (ws, cx) = open(cx, &fixture, &["First.md"]);
    assert_eq!(rows(cx, &ws, "First.md"), ["Alpha.md"]);
    bounds(cx, "base-value:string:Alpha.md");
    assert!(bounds(cx, "base-embed").size.height < px(150.), "one row");
    activate(cx, &ws, "Named.md");
    assert_eq!(rows(cx, &ws, "Named.md"), ["Beta.md"]);
    activate(cx, &ws, "Missing.md");
    assert!(bounds(cx, "base-embed-error").size.height <= px(ERROR_HEIGHT));
    cx.read(|app| {
        assert_eq!(hosted(ws.read(app), "Missing.md").error().unwrap(), "This base has no view named \"Unknown\"")
    });
    fs::write(fixture.root.join("X.base"), TWO_VIEWS.replace("Numbers", "Unknown")).unwrap();
    apply(cx, &ws, vec![VaultEvent::Changed(path("X.base"))]);
    assert_eq!(rows(cx, &ws, "Missing.md"), ["Beta.md"]);
    assert!(bounds(cx, "base-embed").size.height < px(150.), "one row");
}

#[gpui::test]
fn fenced_base_uses_the_host_as_this_and_replies_to_block_edits(cx: &mut TestAppContext) {
    let block = "filters: 'note.team == this.note.team && file.name != this.file.name'\nviews: [{type: table, order: [file.name]}]";
    let red = format!("---\nteam: red\n---\nRed hub\n\n```base\n{block}\n```\n");
    let blue = format!("---\nteam: blue\n---\nBlue hub\n\n```base\n{block}\n```\n");
    let fixture = Fixture::new(&[
        ("Red Hub.md", &red),
        ("Blue Hub.md", &blue),
        ("Red Task.md", "---\nteam: red\n---\nRed"),
        ("Blue Task.md", "---\nteam: blue\n---\nBlue"),
        ("Broken.md", "Start\n\n```base\nviews: [wrong]\n```\n"),
    ]);
    let (ws, cx) = open(cx, &fixture, &["Red Hub.md"]);
    assert_eq!(rows(cx, &ws, "Red Hub.md"), ["Red Task.md"]);
    bounds(cx, "base-row-0");
    activate(cx, &ws, "Blue Hub.md");
    assert_eq!(rows(cx, &ws, "Blue Hub.md"), ["Blue Task.md"]);
    let edit = editor(&ws, cx, "Blue Hub.md");
    cx.update(|_, app| {
        edit.update(app, |editor, cx| {
            let range = editor.host_blocks().first().unwrap().range.clone();
            assert!(editor.edit(
                &Edit { range, text: "filters: 'file.name == \"Red Task.md\"'\nviews: [{type: table}]".into() },
                cx
            ));
        })
    });
    repaint(cx);
    assert_eq!(rows(cx, &ws, "Blue Hub.md"), ["Red Task.md"]);
    activate(cx, &ws, "Broken.md");
    bounds(cx, "base-embed-error");
    cx.read(|app| assert!(hosted(ws.read(app), "Broken.md").error().unwrap().starts_with("views[0]:")));
}

#[gpui::test]
fn embedded_toolbar_switches_views_and_searches_and_its_menu_covers_content(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("X.base", TWO_VIEWS),
        ("Alpha.md", "Alpha"),
        ("Beta.md", "Beta"),
        ("Host.md", "Host\n\n![[X.base]]\n"),
    ]);
    let (ws, cx) = open(cx, &fixture, &["Host.md"]);
    for key in [
        "base-toolbar-results",
        "base-toolbar-sort",
        "base-toolbar-group",
        "base-toolbar-filter",
        "base-toolbar-properties",
        "base-toolbar-new",
    ] {
        assert!(cx.debug_bounds(key).is_none(), "unexpected toolbar control {key}");
    }
    click(cx, "base-toolbar-views");
    cx.read(|app| assert!(ws.read(app).content_covered(app)));
    click(cx, "base-view-1");
    assert_eq!(rows(cx, &ws, "Host.md"), ["Beta.md"]);
    cx.read(|app| assert!(!ws.read(app).content_covered(app)));
    click(cx, "base-toolbar-search");
    bounds(cx, "base-search-field");
    cx.simulate_input("Alpha");
    advance(cx, 200);
    assert!(rows(cx, &ws, "Host.md").is_empty());
    cx.simulate_keystrokes("secondary-a backspace escape");
    advance(cx, 200);
    assert_eq!(rows(cx, &ws, "Host.md"), ["Beta.md"]);
    bounds(cx, "base-toolbar-search");
}

#[gpui::test]
fn editing_a_cell_and_clicking_a_file_value_use_the_base_events(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        (
            "X.base",
            "filters: 'file.name == \"Task.md\" && this.file.name == \"Host.md\"'\nviews: [{type: table, order: [file.file, note.done]}]\n",
        ),
        ("Task.md", "---\ndone: false\n---\nTask"),
        ("Host.md", "Host\n\n![[X.base]]\n"),
    ]);
    let (ws, cx) = open(cx, &fixture, &["Host.md"]);
    let id = cx.read(|app| hosted(ws.read(app), "Host.md").id());
    click(cx, "base-cell-0-1");
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert!(disk(&fixture, "Task.md").contains("done: true"));
    click(cx, "base-value:file:Task.md");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Task.md"));
    cx.read(|app| assert!(ws.read(app).base_index(id).is_none()));
}

const SINGLE_VIEW: &str =
    "filters: 'file.name == \"Task.md\"'\nviews: [{type: table, name: Tasks, order: [file.name]}]";

fn resize_first_column(cx: &mut VisualTestContext) {
    let grab = bounds(cx, "base-width-0").center();
    drag(cx, grab, grab + point(px(65.), px(10.)));
    assert_eq!(bounds(cx, "base-head-0").size.width, px(245.));
}

fn check_width(view: &olivin_bases::model::View) {
    assert_eq!(view.option_numbers("columnSize"), Some(vec![("file.name".into(), 245.)]));
}

#[gpui::test]
fn resizing_an_embed_writes_the_base_and_updates_its_other_copies(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("X.base", SINGLE_VIEW),
        ("Task.md", "Task"),
        ("Host.md", "Host\n\n![[X.base]]\n"),
        ("Peer.md", "Peer\n\n![[X.base#Tasks]]\n"),
    ]);
    let (ws, cx) = open(cx, &fixture, &["X.base", "Peer.md", "Host.md"]);
    activate(cx, &ws, "Host.md");
    resize_first_column(cx);
    check_width(BaseFile::parse(&disk(&fixture, "X.base")).unwrap().views.first().unwrap());
    cx.read(|app| {
        let ws = ws.read(app);
        let tab = ws.tabs.iter().find(|tab| tab.path() == Some(&path("X.base"))).unwrap();
        let TabKind::Base(base) = &tab.kind else { panic!("expected a base tab") };
        check_width(base.current().unwrap());
        check_width(hosted(ws, "Peer.md").base.current().unwrap());
    });
    activate(cx, &ws, "X.base");
    assert_eq!(bounds(cx, "base-head-0").size.width, px(245.));
    let grab = bounds(cx, "base-width-0").center();
    drag(cx, grab, grab + point(px(40.), px(10.)));
    activate(cx, &ws, "Peer.md");
    assert_eq!(bounds(cx, "base-head-0").size.width, px(285.));
}

#[gpui::test]
fn the_embed_does_not_overwrite_an_outside_edit_without_recovery(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("X.base", SINGLE_VIEW), ("Task.md", "Task"), ("Host.md", "Host\n\n![[X.base]]\n")]);
    let (_, cx) = open(cx, &fixture, &["Host.md"]);
    fs::write(fixture.dir.path().join("copies"), "not a folder").unwrap();
    let outside = format!("{SINGLE_VIEW}\n# outside edit\n");
    fs::write(fixture.root.join("X.base"), &outside).unwrap();
    let grab = bounds(cx, "base-width-0").center();
    drag(cx, grab, grab + point(px(65.), px(10.)));
    assert_eq!(disk(&fixture, "X.base"), outside);
    assert_eq!(bounds(cx, "base-head-0").size.width, px(180.));
}

#[gpui::test]
fn resizing_a_block_rewrites_only_its_body_and_saves_the_note(cx: &mut TestAppContext) {
    let note = format!("Host\n\n```base\n{SINGLE_VIEW}\n```\n\nEnd\n");
    let fixture = Fixture::new(&[("Host.md", &note), ("Task.md", "Task")]);
    let (ws, cx) = open(cx, &fixture, &["Host.md"]);
    resize_first_column(cx);
    advance(cx, 1100);
    let saved = disk(&fixture, "Host.md");
    let body = saved.strip_prefix("Host\n\n```base\n").unwrap().strip_suffix("\n```\n\nEnd\n").unwrap();
    let base = BaseFile::parse(body).unwrap();
    check_width(base.views.first().unwrap());
    assert_eq!(body, base.to_yaml().trim_end_matches('\n'));
    assert_eq!(rows(cx, &ws, "Host.md"), ["Task.md"]);
}

#[gpui::test]
fn disk_changes_to_the_base_and_vault_records_refresh_the_embed(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("X.base", "views: [{type: table, filters: 'note.ready == true', order: [file.name]}]\n"),
        ("Task.md", "---\nready: true\n---\nTask"),
        ("Host.md", "Host\n\n![[X.base]]\n"),
    ]);
    let (ws, cx) = open(cx, &fixture, &["Host.md"]);
    assert_eq!(rows(cx, &ws, "Host.md"), ["Task.md"]);
    fs::write(
        fixture.root.join("X.base"),
        "views: [{type: table, filters: 'note.ready == false', order: [file.name]}]\n",
    )
    .unwrap();
    apply(cx, &ws, vec![VaultEvent::Changed(path("X.base"))]);
    assert!(rows(cx, &ws, "Host.md").is_empty());
    fs::write(fixture.root.join("Task.md"), "---\nready: false\n---\nTask").unwrap();
    apply(cx, &ws, vec![VaultEvent::Changed(path("Task.md"))]);
    assert_eq!(rows(cx, &ws, "Host.md"), ["Task.md"]);
    let id = cx.read(|app| hosted(ws.read(app), "Host.md").id());
    cx.update(|window, app| ws.update(app, |ws, cx| ws.close(ws.active.unwrap(), window, cx)));
    cx.read(|app| {
        let ws = ws.read(app);
        assert!(ws.base_index(id).is_none());
        assert!(ws.base(id).is_none());
    });
}

#[gpui::test]
fn delayed_base_edits_do_not_overwrite_a_replaced_or_deleted_block(cx: &mut TestAppContext) {
    let note = format!("Host\n\n```base\n{SINGLE_VIEW}\n```\n");
    let fixture = Fixture::new(&[("Host.md", &note)]);
    let (ws, cx) = open(cx, &fixture, &["Host.md"]);
    let host = editor(&ws, cx, "Host.md");
    ws.update(cx, |ws, cx| {
        let id = hosted(ws, "Host.md").id();
        for text in ["Host\n\n```base\nviews: []\n```\n", "Host"] {
            host.update(cx, |editor, cx| {
                assert!(editor.edit(&Edit { range: 0..editor.text().len(), text: text.into() }, cx));
            });
            ws.save_host_base(ws.active.unwrap(), id, BaseFile::parse(SINGLE_VIEW).unwrap(), 0, cx);
            assert_eq!(host.read(cx).text(), text);
        }
    });
}

#[gpui::test]
fn inserting_a_base_respects_markdown_link_preferences(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Host.md", "")]);
    let (ws, cx) = open(cx, &fixture, &["Host.md"]);
    ws.update(cx, |ws, cx| {
        ws.use_wikilinks = false;
        ws.insert_base(cx);
    });
    assert_eq!(crate::ui_tests::text(cx, &ws).as_deref(), Some("![Untitled.base](Untitled.base)"));
    assert!(BaseFile::parse(&disk(&fixture, "Untitled.base")).is_ok());
}

#[gpui::test]
fn insert_command_creates_numbered_bases_beside_the_note_at_its_caret(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Folder/Host.md", "left right\n"), ("X.base", SINGLE_VIEW)]);
    let (ws, cx) = open(cx, &fixture, &["Folder/Host.md"]);
    let command = |cx: &mut VisualTestContext| {
        let command = crate::commands::find("bases:insert").unwrap();
        cx.update(|window, app| window.dispatch_action((command.action)(), app));
        repaint(cx);
    };
    cx.simulate_keystrokes("right right right right right");
    command(cx);
    cx.simulate_keystrokes("end enter");
    command(cx);
    for name in ["Folder/Untitled.base", "Folder/Untitled 1.base"] {
        let file = BaseFile::parse(&disk(&fixture, name)).unwrap();
        assert_eq!(file.views.first().unwrap().name.as_deref(), Some("Table"));
    }
    let host = editor(&ws, cx, "Folder/Host.md");
    cx.read(|app| assert_eq!(host.read(app).text(), "left ![[Untitled.base]]right\n![[Untitled 1.base]]\n"));
    assert_eq!(titles(cx, &ws), ["Host"]);
    activate(cx, &ws, "X.base");
    command(cx);
    assert!(!fixture.root.join("Untitled.base").exists());
    assert_eq!(titles(cx, &ws), ["Host", "X"]);
}

#[gpui::test]
fn a_base_in_a_note_is_as_high_as_its_rows_and_the_wheel_scrolls_the_note(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..40).map(|n| format!("Row {n:02}.md")).collect();
    for kind in ["table", "list", "cards", "kanban"] {
        let group = if kind == "kanban" { ", groupBy: {property: file.folder, direction: ASC}" } else { "" };
        let host = format!(
            "Host\n\n```base\nfilters: 'file.name.startsWith(\"Row\")'\nviews: [{{type: {kind}, order: [file.name]{group}}}]\n```\n{}",
            "More\n".repeat(80)
        );
        let mut files = vec![("Host.md", host.as_str())];
        files.extend(names.iter().map(|name| (name.as_str(), "text")));
        let fixture = Fixture::new(&files);
        let (_, cx) = open(cx, &fixture, &["Host.md"]);
        repaint(cx);
        repaint(cx);
        let embed = bounds(cx, "base-embed");
        assert!(embed.size.height > px(500.), "{kind}: {embed:?}");
        let last = bounds(cx, "base-value:string:Row 39.md");
        assert!(last.bottom() <= embed.bottom() + px(1.), "{kind}: {last:?} in {embed:?}");
        cx.simulate_event(gpui::ScrollWheelEvent {
            position: point(embed.center().x, embed.top() + px(100.)),
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-50.))),
            modifiers: gpui::Modifiers::none(),
            touch_phase: gpui::TouchPhase::Moved,
        });
        repaint(cx);
        assert_eq!(bounds(cx, "base-embed").top(), embed.top() - px(50.), "{kind}");
        assert_eq!(bounds(cx, "base-embed").size, embed.size, "{kind}");
    }
}

fn query_counts(ws: &Entity<Workspace>, cx: &VisualTestContext) -> Vec<Option<String>> {
    cx.read(|app| {
        let ws = ws.read(app);
        assert!(ws.search.is_none(), "a query in a note does not open the search panel");
        ws.tabs
            .iter()
            .flat_map(|tab| &tab.note_bases.queries)
            .map(|(_, panel)| panel.read(app).count_for_test())
            .collect()
    })
}

#[gpui::test]
fn query_block_opens_a_matching_line_and_keeps_the_source(cx: &mut TestAppContext) {
    let source = "Links\n\n```query\npath:Target needle\n```\n";
    let target = "Résumé\nneedle here\n";
    let fixture = Fixture::new(&[("Host.md", source), ("Target.md", target), ("Elsewhere.md", "needle")]);
    let (ws, cx) = open(cx, &fixture, &["Host.md"]);
    advance(cx, 300);
    assert_eq!(query_counts(&ws, cx), [Some("1 note".into())]);
    bounds(cx, "query-block");
    click(cx, "search-row-1");
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Target.md"));
    let view = editor(&ws, cx, "Target.md");
    assert_eq!(cx.read(|app| view.read(app).cursor()), "Résumé\n".len());
    assert_eq!(disk(&fixture, "Host.md"), source);
}

#[gpui::test]
fn query_blocks_follow_vault_changes_and_fence_edits_without_the_sidebar(cx: &mut TestAppContext) {
    let source = "Search\n\n```QuErY\npath:Target needle\n```\n\n```query\npath:Elsewhere\n```\n";
    let fixture = Fixture::new(&[("Host.md", source), ("Target.md", "nothing"), ("Elsewhere.md", "text")]);
    let (ws, cx) = open(cx, &fixture, &["Host.md"]);
    advance(cx, 300);
    assert_eq!(query_counts(&ws, cx), [Some("No results".into()), Some("1 note".into())]);
    fs::write(fixture.root.join("Target.md"), "needle").unwrap();
    apply(cx, &ws, vec![VaultEvent::Changed(path("Target.md"))]);
    advance(cx, 300);
    assert_eq!(query_counts(&ws, cx), [Some("1 note".into()), Some("1 note".into())]);
    let view = editor(&ws, cx, "Host.md");
    view.update(cx, |editor, cx| {
        let range = editor.host_blocks().first().unwrap().range.clone();
        assert!(editor.edit(&Edit { range, text: "path:Absent".into() }, cx));
    });
    advance(cx, 300);
    assert_eq!(query_counts(&ws, cx), [Some("No results".into()), Some("1 note".into())]);
    view.update(cx, |editor, cx| {
        assert!(editor.edit(&Edit { range: 0..editor.text().len(), text: "Plain text".into() }, cx));
    });
    repaint(cx);
    assert!(query_counts(&ws, cx).is_empty());
}

#[gpui::test]
fn query_block_note_row_opens_the_file(cx: &mut TestAppContext) {
    let source = "Search\n\n```query\npath:Target\n```\n";
    let fixture = Fixture::new(&[("Host.md", source), ("Target.md", "One")]);
    let (ws, cx) = open(cx, &fixture, &["Host.md"]);
    advance(cx, 300);
    click(cx, "search-row-0");
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Target.md"));
}
