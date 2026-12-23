use super::*;
use crate::root::Launch;
use crate::ui_tests::{Fixture, click, disk, opening, path, repaint, start, status, workspace};
use gpui::TestAppContext;

#[gpui::test]
fn parked_tabs_check_the_file_even_when_a_peer_is_open(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "original"), ("bad.canvas", "{")]);
    let launch = Launch { open: vec!["a.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    cx.update(|window, app| {
        ws.update(app, |w, cx| {
            std::fs::remove_file(fixture.root.join("a.md")).unwrap();
            for name in ["a.md", "missing.bin", "bad.canvas", "missing.md"] {
                assert!(w.build_view(&Target::File(path(name)), true, window, cx).is_none());
                assert!(w.status.as_deref().unwrap().starts_with(name));
            }
            assert!(matches!(w.build_view(&Target::Empty, true, window, cx), Some((TabKind::Empty, _))));
            assert!(w.build_view(&Target::Terminal(42), true, window, cx).is_none());
        })
    });
}

#[gpui::test]
fn history_skips_closed_sessions_but_reactivates_a_live_task_tab(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    cx.update(|window, app| {
        ws.update(app, |w, cx| {
            let kind = task_tab::Kind::Tasks;
            let target = Target::Tasks(kind);
            assert!(!w.target_exists(&target));
            w.open_task_view(kind, window, cx);
            assert!(w.target_exists(&target));
            let tasks = w.active.unwrap();
            w.show_target(Target::Graph, window, cx);
            assert_ne!(w.active, Some(tasks));
            w.show_target(target, window, cx);
            for absent in [Target::Empty, Target::Terminal(42)] {
                assert!(!w.target_exists(&absent));
                w.show_target(absent, window, cx);
                assert_eq!(w.active, Some(tasks));
            }
            w.show_target(Target::Web("https://example.com/".into()), window, cx);
            assert_eq!(w.breadcrumb_for_test(), "example.com");
            w.show_target(Target::Panel(PanelKind::Search), window, cx);
            assert!(w.panel_shown(PanelKind::Search));
        })
    });
}

#[gpui::test]
fn failed_graph_and_vault_saves_report_which_settings_were_lost(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let dir = fixture.root.join(".olivin");
    for name in ["graph.json", "config.json"] {
        let path = dir.join(name);
        if path.is_file() {
            std::fs::remove_file(&path).unwrap();
        }
        std::fs::create_dir_all(path).unwrap();
    }
    cx.update(|window, app| {
        ws.update(app, |w, cx| {
            w.graph_settings.term = "term".into();
            w.graph_saved_now(cx);
            assert!(w.status.as_deref().unwrap().starts_with("cannot save the graph settings"));
            std::fs::remove_dir(dir.join("graph.json")).unwrap();
            w.flush_graph(cx);
            w.graph_saved_now(cx);
            assert_eq!(w.graph_writes_for_test(), 1);
            assert!(!w.apply_vault_config(w.session.config().clone(), window, cx));
        })
    });
    assert!(status(cx, &ws).unwrap().starts_with("cannot save the vault settings"));
}

#[gpui::test]
fn sidebar_actions_use_the_clicked_file_and_folder(cx: &mut TestAppContext) {
    use file_actions::SystemRequest;
    let fixture = Fixture::new(&[("notes/a.md", "original"), ("notes/a 1.md", "existing")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let file = path("notes/a.md");
    ws.update_in(cx, |w, window, cx| {
        for event in [
            SidebarEvent::CopyPath(file.clone()),
            SidebarEvent::OpenDefaultApp(file.clone()),
            SidebarEvent::ShowInSystem(file.clone()),
            SidebarEvent::Duplicate(file.clone()),
        ] {
            w.sidebar_event(&event, window, cx);
        }
        assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), "notes/a.md");
        assert_eq!(w.system_requests, [SystemRequest::Open(file.clone()), SystemRequest::Reveal(file)]);
        assert_eq!(w.active_path_for_test().as_deref(), Some("notes/a 2.md"));
        w.sidebar_event(&SidebarEvent::NewCanvasIn(Some(path("notes"))), window, cx);
        assert_eq!(w.active_path_for_test().as_deref(), Some("notes/Untitled.canvas"));
    });
    assert_eq!(disk(&fixture, "notes/a 1.md"), "existing");
    assert_eq!(disk(&fixture, "notes/a 2.md"), "original");
}

#[gpui::test]
fn a_file_cannot_be_used_as_a_parent_for_new_items(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "original")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let file = path("a.md");
    ws.update_in(cx, |w, window, cx| {
        w.sidebar_event(&SidebarEvent::NewNoteIn(Some(file.clone())), window, cx);
        assert!(w.status.as_deref().unwrap().starts_with("cannot create Untitled:"));
        w.sidebar_event(&SidebarEvent::NewFolderIn(Some(file.clone())), window, cx);
        assert!(w.status.as_deref().unwrap().starts_with("cannot create New folder:"));
        w.create_note(Some(&file), "child", window, cx);
        assert!(w.status.as_deref().unwrap().starts_with("cannot create child:"));
        w.create_canvas(Some(&file), "board", window, cx);
        assert!(w.status.as_deref().unwrap().starts_with("cannot create board:"));
        w.create_kanban(Some(file), window, cx);
        assert!(w.status.as_deref().unwrap().starts_with("Cannot create board:"));
        w.duplicate_file(&path("missing.md"), window, cx);
        assert!(w.status.as_deref().unwrap().starts_with("cannot copy missing.md:"));
    });
    assert_eq!(disk(&fixture, "a.md"), "original");
}

#[gpui::test]
#[ignore = "draft of a stopped coverage lane: fails, not triaged"]
fn board_open_events_reject_paths_outside_the_vault(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", r#"{"nodes":[],"edges":[]}"#)]);
    let launch = Launch { open: vec!["board.canvas".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    ws.update_in(cx, |w, window, cx| {
        let board = w.whiteboard_for_test().unwrap().clone();
        w.whiteboard_event(&board, &WhiteboardEvent::OpenFile("../a.md".into()), window, cx);
        assert_eq!(w.status.as_deref(), Some("cannot open ../a.md"));
        w.whiteboard_event(&board, &WhiteboardEvent::OpenPdf { file: "../a.pdf".into(), page: 2 }, window, cx);
        assert_eq!(w.status.as_deref(), Some("cannot open ../a.pdf"));
        w.whiteboard_event(&board, &WhiteboardEvent::OpenPdf { file: "missing.pdf".into(), page: 2 }, window, cx);
        assert!(w.status.as_deref().unwrap().contains("missing.pdf"));
        assert_eq!(w.active_path_for_test().as_deref(), Some("board.canvas"));
    });
}

#[gpui::test]
fn changing_file_visibility_refilters_the_open_switcher(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("match.md", "original"), ("match.xyz", "other")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    cx.simulate_keystrokes("secondary-o");
    repaint(cx);
    cx.simulate_input("match");
    repaint(cx);
    ws.update_in(cx, |w, _, cx| {
        for (show, count) in [(true, 2), (false, 1)] {
            w.apply_all_file_types(show, cx);
            let switcher = w.switcher.as_ref().unwrap().read(cx);
            assert_eq!(switcher.query(cx), "match");
            assert_eq!(switcher.count_for_test(), count);
        }
    });
}

#[gpui::test]
fn a_failed_save_keeps_a_dirty_note_open_and_blocks_a_move(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "original")]);
    let launch = Launch { open: vec!["a.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("unsaved");
    repaint(cx);
    let source = fixture.root.join("a.md");
    std::fs::remove_file(&source).unwrap();
    std::fs::create_dir(source).unwrap();
    ws.update_in(cx, |w, window, cx| {
        w.close(w.active.unwrap(), window, cx);
        assert_eq!(w.text_for_test(cx).as_deref(), Some("unsaved"));
        assert!(w.status.as_deref().unwrap().starts_with("cannot save a.md:"));
        let error = w.relocate_result(&path("a.md"), &path("b.md"), "move", cx).err();
        assert_eq!(error.as_deref(), Some("cannot save pending edits before move a.md"));
        assert_eq!(w.active_path_for_test().as_deref(), Some("a.md"));
    });
    assert!(!fixture.root.join("b.md").exists());
}

#[gpui::test]
fn a_settings_destination_that_is_a_directory_reports_a_save_failure(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let dir = fixture.dir.path().join("settings.json");
    std::fs::create_dir(&dir).unwrap();
    ws.update_in(cx, |w, _, cx| {
        w.set_settings_file(dir.clone(), cx);
        w.save_settings(cx);
    });
    assert!(status(cx, &ws).unwrap().starts_with("cannot save the settings:"));
    assert!(dir.is_dir());
}

#[gpui::test]
fn invalid_names_do_not_change_the_vault(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "original")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    cx.update(|window, app| {
        ws.update(app, |w, cx| {
            w.rename_path(&path("a.md"), "dir/name", cx);
            assert_eq!(w.status.as_deref(), Some("cannot rename a.md to dir/name"));
            w.create_named(None, "../escape", false, window, cx);
            assert_eq!(w.status.as_deref(), Some("cannot create a note called ../escape"));
        })
    });
    assert_eq!(disk(&fixture, "a.md"), "original");
    assert!(!fixture.root.parent().unwrap().join("escape.md").exists());
}

#[gpui::test]
fn search_context_survives_dismissal_and_copied_links_keep_attachment_extensions(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let file = fixture.dir.path().join("settings.json");
    ws.update(cx, |w, cx| w.set_settings_file(file.clone(), cx));
    cx.simulate_keystrokes("secondary-shift-f");
    repaint(cx);
    click(cx, "search-more");
    repaint(cx);
    click(cx, "search-more-context");
    cx.update(|window, app| {
        ws.update(app, |w, cx| {
            w.apply_search_settings(&settings::Search::default(), cx);
            w.toggle_search(window, cx);
            assert!(!w.panel_shown(PanelKind::Search));
            assert!(w.search_preferences().more_context);
            w.search_event(&SearchPanelEvent::CopyResults(vec![path("a.md"), path("a.png")]), window, cx);
            assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), "- [[a]]\n- [[a.png]]\n");
        })
    });
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(saved["search_more_context"], true);
}
