//! End-to-end flows through the whole app in a headless window.

use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px};
use olivin_canvas::CanvasDoc;
use olivin_vault::{Vault, VaultConfig};

use crate::root::Root;
use crate::ui_tests::{
    Fixture, active_path, advance, backlinks, bounds, click, disk, double_click, opening, repaint, right_click, row_of,
    start, status, text, titles, workspace,
};

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

fn type_text(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    repaint(cx);
}

#[gpui::test]
fn saving_a_new_note_writes_the_typed_text(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    click(cx, "New note");
    click(cx, "document");
    let body = "Grüße aus 東京 🌱";
    type_text(cx, body);
    press(cx, "secondary-s");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Untitled.md"));
    assert_eq!(text(cx, &ws).as_deref(), Some(body));
    assert_eq!(disk(&fixture, "Untitled.md"), body);
}

/// Click inside a link at the start of the editor's centred text column.
fn follow_first_link(cx: &mut VisualTestContext) {
    let document = bounds(cx, "document");
    let left = document.left() + ((document.size.width - px(700.)) / 2.).max(px(32.));
    cx.simulate_click(point(left + px(18.), document.top() + px(39.)), Modifiers::secondary_key());
    repaint(cx);
}

#[gpui::test]
fn following_a_typed_link_creates_and_opens_its_missing_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Index.md", "")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    click(cx, "row-0");
    type_text(cx, "[[Field notes"); // The editor supplies the closing brackets.
    press(cx, "escape end secondary-s");
    assert_eq!(disk(&fixture, "Index.md"), "[[Field notes]]");
    assert!(!fixture.root.join("Field notes.md").exists());

    follow_first_link(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Field notes.md"));
    assert_eq!(text(cx, &ws).as_deref(), Some(""));
    assert_eq!(disk(&fixture, "Field notes.md"), "");
}

#[gpui::test]
fn clicking_a_heading_or_block_link_places_the_caret_at_its_target(cx: &mut TestAppContext) {
    let body = "Introduction\n\n## Details\n\nA paragraph ^item\n";
    let fixture =
        Fixture::new(&[("Heading.md", "[[Note#Details]]"), ("Block.md", "[[Note#^item]]"), ("Note.md", body)]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    for (name, target) in [("Heading.md", "## Details"), ("Block.md", "A paragraph")] {
        click(cx, &row_of(cx, &ws, name));
        follow_first_link(cx);
        assert_eq!(active_path(cx, &ws).as_deref(), Some("Note.md"));
        let caret = cx.read(|app| ws.read(app).note_for_test().unwrap().read(app).cursor());
        assert_eq!(caret, body.find(target).unwrap(), "following the link in {name}");
    }
}

#[gpui::test]
fn renaming_a_note_updates_open_and_closed_sources_and_backlinks(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("Old.md", "# Plan\n\n[[Open]]"),
        ("Open.md", "[[Old]] and [[Old|again]]"),
        ("Closed.md", "See also:\r\n[[Old#Plan|details]]\r\n"),
    ]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    click(cx, &row_of(cx, &ws, "Open.md"));
    click(cx, &row_of(cx, &ws, "Old.md"));
    press(cx, "f2");
    type_text(cx, "New plan");
    press(cx, "enter");

    assert_eq!(active_path(cx, &ws).as_deref(), Some("New plan.md"));
    assert_eq!(disk(&fixture, "Open.md"), "[[New plan]] and [[New plan|again]]");
    assert_eq!(disk(&fixture, "Closed.md"), "See also:\r\n[[New plan#Plan|details]]\r\n");
    assert_eq!(backlinks(cx, &ws), ["Closed", "Open"]);
    click(cx, "tab-0-label");
    assert_eq!(text(cx, &ws).unwrap(), disk(&fixture, "Open.md"));
    assert_eq!(backlinks(cx, &ws), ["New plan"]);
}

#[gpui::test]
fn tags_pane_renames_a_new_tag_in_every_saved_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    // Headless windows have no recovery store for the bulk edit.
    let mut config = VaultConfig::default();
    config.recovery.on = false;
    config.save(&Vault::open(&fixture.root).unwrap()).unwrap();
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    click(cx, "right-tab-tags");
    let tags = |cx: &VisualTestContext| cx.read(|app| ws.read(app).tags_for_test().read(app).rows_for_test());
    assert!(tags(cx).is_empty());
    for (row, count) in [("row-0", 1), ("row-1", 2)] {
        click(cx, row);
        type_text(cx, "#draft ");
        press(cx, "secondary-s");
        assert_eq!(tags(cx), [("#draft".into(), 0, count)]);
    }

    right_click(cx, "tags-row-0");
    click(cx, "tags-rename");
    repaint(cx);
    type_text(cx, "ready");
    click(cx, "tag-confirm-rename");
    for _ in 0..200 {
        if status(cx, &ws).is_some_and(|message| message.starts_with("Renamed")) {
            break;
        }
        advance(cx, 16);
    }
    assert_eq!(status(cx, &ws).as_deref(), Some("Renamed #draft to #ready in 2 notes"));
    assert_eq!(tags(cx), [("#ready".into(), 0, 2)]);
    assert_eq!(disk(&fixture, "a.md"), "#ready one");
    assert_eq!(disk(&fixture, "b.md"), "#ready two");
}

#[gpui::test]
fn a_reopened_whiteboard_keeps_its_text_card_and_opens_a_note_card(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Map.md", "Directions")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    click(cx, "New whiteboard");
    repaint(cx);
    double_click(cx, "document");
    repaint(cx);
    type_text(cx, "Meet here");
    press(cx, "escape");
    advance(cx, 1100); // Let the whiteboard autosave.
    let saved = CanvasDoc::from_json(&disk(&fixture, "Untitled.canvas")).unwrap();
    assert_eq!(saved.nodes.len(), 1);
    assert_eq!(saved.nodes[0].text.as_deref(), Some("Meet here"));

    press(cx, "secondary-w");
    assert!(titles(cx, &ws).is_empty());
    click(cx, &row_of(cx, &ws, "Untitled.canvas"));
    cx.read(|app| assert_eq!(ws.read(app).whiteboard_for_test().unwrap().read(app).doc(), &saved));

    // Add to whiteboard places the note on top at the centre of the view.
    right_click(cx, &row_of(cx, &ws, "Map.md"));
    click(cx, "menu-item-6");
    repaint(cx);
    // A double click edits the note card in place, and the edit reaches the note.
    double_click(cx, "document");
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Untitled.canvas"), "the board stays in front");
    press(cx, "secondary-end");
    type_text(cx, " north");
    press(cx, "escape");
    advance(cx, 1100); // Let the note autosave.
    assert_eq!(disk(&fixture, "Map.md"), "Directions north");

    // The card menu's "Open" opens the note in a tab.
    right_click(cx, "document");
    click(cx, "board-menu-item-0-0");
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Map.md"));
    assert_eq!(text(cx, &ws).as_deref(), Some("Directions north"));
}

#[gpui::test]
fn opening_the_graph_shows_every_note_and_each_resolved_link(cx: &mut TestAppContext) {
    let fixture =
        Fixture::new(&[("A.md", "[[B]] and [[C|see also]]"), ("B.md", ""), ("C.md", ""), ("Isolated.md", "No links")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    click(cx, "Graph");
    assert_eq!(titles(cx, &ws), ["Graph"]);
    cx.read(|app| {
        let ws = ws.read(app);
        assert_eq!(ws.graph_ids_for_test(), ["A.md", "B.md", "C.md", "Isolated.md"]);
        let mut edges = ws.graph_edges_for_test();
        edges.sort();
        assert_eq!(edges, [("A.md".into(), "B.md".into()), ("A.md".into(), "C.md".into())]);
    });
}

#[gpui::test]
fn closing_and_reopening_the_vault_restores_tab_order_and_the_active_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two"), ("c.md", "three")]);
    {
        let (root, window) = start(cx, &fixture, opening(&fixture));
        let ws = workspace(window, &root);
        for row in ["row-2", "row-0", "row-1"] {
            click(window, row);
        }
        click(window, "tab-1-label");
        assert_eq!(active_path(window, &ws).as_deref(), Some("a.md"));
        // Close before the delayed layout save runs.
        window.update(Root::close_window);
    }
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    assert_eq!(titles(cx, &ws), ["c", "a", "b"]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
    assert_eq!(text(cx, &ws).as_deref(), Some("one"));
}
