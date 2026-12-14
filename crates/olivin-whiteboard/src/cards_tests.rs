//! Groups, web cards, narrowed file cards and the copy of a selection on a real
//! window: what the pointer, the keys and the host leave in the document, in
//! the selection, in the undo steps and in the events.

use gpui::{Modifiers, TestAppContext, VisualTestContext};

use super::*;
use crate::ui_tests::*;

/// The open label field: the link or the group it writes, and its text.
fn label_editing(view: &Entity<WhiteboardView>, cx: &TestAppContext) -> Option<(String, String)> {
    view.read_with(cx, |view, cx| {
        let label = view.label_edit.as_ref()?;
        Some((label.edge.clone(), label.editor.read(cx).text().to_owned()))
    })
}

/// The label of the group `id`.
fn label_of(view: &Entity<WhiteboardView>, cx: &TestAppContext, id: &str) -> Option<String> {
    view.read_with(cx, |view, _| view.doc.node(id).and_then(|node| node.label.clone()))
}

/// The selected cards, as the host asks for them.
fn cards_of(view: &Entity<WhiteboardView>, cx: &TestAppContext) -> Vec<CardInfo> {
    view.read_with(cx, |view, _| view.selected_cards())
}

/// A board that allows everything and snaps nothing, so a card lands where the
/// test puts it.
fn plain() -> BoardSettings {
    BoardSettings { snap_to_grid: false, snap_to_objects: false, read_only: false }
}

fn set(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext, settings: BoardSettings) {
    view.update(cx, |view, cx| view.set_settings(settings, cx));
    paint(view, cx);
}

/// A group of 200 by 200 at the origin, named `label`.
fn frame(label: &str) -> Node {
    group("frame", Rect::from_origin_size(Vec2::ZERO, Vec2::new(200.0, 200.0)), label)
}

/// The point of the label of the group at the origin, at the camera of the
/// tests.
fn on_the_label() -> Vec2 {
    Vec2::new(10.0, -12.0)
}

#[gpui::test]
fn a_group_is_made_around_the_selection_with_its_label_in_edit(cx: &mut TestAppContext) {
    let (doc, one, two) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    shift_click(&view, cx, at(camera(), Vec2::new(250.0, 50.0)));
    assert_eq!(selected(&view, cx), vec![one.clone(), two.clone()]);
    let log = events(&view, cx);

    cx.update(|window, cx| view.update(cx, |view, cx| view.create_group(Vec2::new(900.0, 900.0), window, cx)));
    paint(&view, cx);

    let board = board_of(&view, cx);
    let Some(group) = board.nodes.first().cloned() else {
        return;
    };
    assert_eq!(group.kind, NodeType::Group, "the group lies behind every card");
    assert_eq!(group.rect(), Rect::from_origin_size(Vec2::new(-20.0, -20.0), Vec2::new(340.0, 140.0)));
    assert_eq!(group.label, None, "a new group has no label");
    assert_eq!(selected(&view, cx), vec![group.id.clone()], "the group is the selection");
    assert_eq!(label_editing(&view, cx), Some((group.id.clone(), String::new())), "and its label is in edit");
    assert_eq!(*log.borrow(), vec!["changed".to_owned()]);
    assert_eq!(steps(&view, cx), (true, false));

    // The field takes the keys; escape leaves the group without a label.
    keys(&view, cx, "escape");
    assert_eq!(label_editing(&view, cx), None);
    assert_eq!(*log.borrow(), vec!["changed".to_owned()], "an empty label is no change");

    keys(&view, cx, "secondary-z");
    assert_eq!(board_of(&view, cx).nodes.len(), 2, "one step back, the group is gone");
}

#[gpui::test]
fn an_empty_group_is_four_hundred_by_three_hundred_at_the_point(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let at = Vec2::new(400.0, 300.0);

    cx.update(|window, cx| view.update(cx, |view, cx| view.create_group(at, window, cx)));
    paint(&view, cx);

    let board = board_of(&view, cx);
    let Some(group) = board.nodes.first().cloned() else {
        return;
    };
    assert_eq!(group.kind, NodeType::Group);
    assert_eq!(group.rect().size(), Vec2::new(400.0, 300.0));
    assert!(close(group.rect().center(), at), "the middle is the point: {:?}", group.rect());
    assert_eq!(selected(&view, cx), vec![group.id.clone()]);
    assert_eq!(label_editing(&view, cx), Some((group.id.clone(), String::new())));
}

#[gpui::test]
fn a_double_click_on_the_label_of_a_group_writes_it(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(frame("Reading"));
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let log = events(&view, cx);

    double_click(&view, cx, at(camera(), on_the_label()));
    assert_eq!(label_editing(&view, cx), Some(("frame".to_owned(), "Reading".to_owned())));
    assert!(log.borrow().is_empty(), "opening a field changes nothing");

    keys(&view, cx, "space");
    keys(&view, cx, "about");
    keys(&view, cx, "enter");
    assert_eq!(label_of(&view, cx, "frame").as_deref(), Some("Reading about"));
    assert_eq!(label_editing(&view, cx), None, "enter ends the field");
    assert_eq!(*log.borrow(), vec!["changed".to_owned()]);
    assert_eq!(steps(&view, cx), (true, false), "one step for one label");
}

#[gpui::test]
fn escape_and_a_click_elsewhere_keep_the_label_that_was_typed(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(frame(""));
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    // A group without a label opens an empty field at the same place.
    double_click(&view, cx, at(camera(), on_the_label()));
    assert_eq!(label_editing(&view, cx), Some(("frame".to_owned(), String::new())));
    keys(&view, cx, "first");
    keys(&view, cx, "escape");
    assert_eq!(label_of(&view, cx, "frame").as_deref(), Some("first"), "escape keeps it");

    double_click(&view, cx, at(camera(), on_the_label()));
    keys(&view, cx, "space");
    keys(&view, cx, "second");
    click(&view, cx, at(camera(), Vec2::new(400.0, 300.0)));
    assert_eq!(label_of(&view, cx, "frame").as_deref(), Some("first second"), "a click elsewhere keeps it too");
    assert_eq!(label_editing(&view, cx), None);
}

#[gpui::test]
fn a_label_of_only_white_space_takes_the_label_away(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(frame("old"));
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    double_click(&view, cx, at(camera(), on_the_label()));
    keys(&view, cx, "backspace backspace backspace");
    keys(&view, cx, "space space");
    keys(&view, cx, "enter");
    assert_eq!(label_of(&view, cx, "frame"), None, "white space is no label");
}

#[gpui::test]
fn a_label_that_did_not_change_is_no_step_and_no_event(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(frame("Reading"));
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let log = events(&view, cx);
    let before = board_of(&view, cx);

    double_click(&view, cx, at(camera(), on_the_label()));
    keys(&view, cx, "enter");
    assert_eq!(label_editing(&view, cx), None);
    assert_eq!(board_of(&view, cx), before);
    assert!(log.borrow().is_empty(), "the same label is nothing to save");
    assert_eq!(steps(&view, cx), (false, false));
}

#[gpui::test]
fn rename_group_writes_the_one_selected_group_and_nothing_for_two(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(frame("Reading"));
    doc.nodes.push(group("other", Rect::from_origin_size(Vec2::new(400.0, 0.0), Vec2::new(200.0, 200.0)), "Other"));
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    click(&view, cx, at(camera(), Vec2::new(100.0, 100.0)));
    assert_eq!(selected(&view, cx), vec!["frame".to_owned()]);
    cx.update(|window, cx| view.update(cx, |view, cx| view.rename_group(window, cx)));
    paint(&view, cx);
    assert_eq!(label_editing(&view, cx), Some(("frame".to_owned(), "Reading".to_owned())));
    keys(&view, cx, "escape");

    shift_click(&view, cx, at(camera(), Vec2::new(500.0, 100.0)));
    assert_eq!(selected(&view, cx).len(), 2);
    cx.update(|window, cx| view.update(cx, |view, cx| view.rename_group(window, cx)));
    paint(&view, cx);
    assert_eq!(label_editing(&view, cx), None, "two groups leave no one label to write");

    // The empty board selects nothing, and a key selects the two groups.
    click(&view, cx, at(camera(), Vec2::new(200.0, 250.0)));
    assert!(selected(&view, cx).is_empty(), "the empty board selects nothing");
    keys(&view, cx, "secondary-a");
    assert_eq!(selected(&view, cx).len(), 2);
}

#[gpui::test]
fn a_web_card_opens_from_a_double_click_and_from_the_key_of_the_platform(cx: &mut TestAppContext) {
    let (view, cx) = open(CanvasDoc::default(), cx);
    place(&view, cx, camera());
    let log = events(&view, cx);
    let placed = Vec2::new(200.0, 100.0);

    cx.update(|_, cx| view.update(cx, |view, cx| view.add_web_card("example.org", placed, cx)));
    paint(&view, cx);
    let board = board_of(&view, cx);
    let Some(page) = board.nodes.first().cloned() else {
        return;
    };
    assert_eq!(page.kind, NodeType::Link);
    assert_eq!(page.rect(), Rect::from_center_size(placed, crate::interact::FILE_CARD), "400 by 300 at the point");
    assert_eq!(page.url.as_deref(), Some("https://example.org"), "an address without a scheme is given one");
    assert_eq!(selected(&view, cx), vec![page.id.clone()], "the card is selected");
    assert_eq!(*log.borrow(), vec!["changed".to_owned()]);

    // The host of the address stands above the card.
    repaint(&view, cx);
    assert_eq!(text_size(&view, cx, "example.org"), Some(f32::from(FONT_UI_SMALL)));

    let middle = at(camera(), placed);
    double_click(&view, cx, middle);
    assert_eq!(*log.borrow(), vec!["changed".to_owned(), "open url https://example.org".to_owned()]);
    assert_eq!(editing(&view, cx), None, "a web card has no text to write");

    cx.simulate_click(middle, Modifiers::secondary_key());
    paint(&view, cx);
    assert_eq!(log.borrow().last().map(String::as_str), Some("open url https://example.org"));
    assert_eq!(log.borrow().len(), 3, "a press with the key of the platform opens it once");
}

#[gpui::test]
fn a_web_card_of_white_space_is_no_card(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let log = events(&view, cx);
    let before = board_of(&view, cx);

    cx.update(|_, cx| view.update(cx, |view, cx| view.add_web_card("   ", Vec2::new(600.0, 400.0), cx)));
    paint(&view, cx);
    assert_eq!(board_of(&view, cx), before);
    assert!(log.borrow().is_empty());
    assert_eq!(steps(&view, cx), (false, false));
}

#[gpui::test]
fn add_file_card_at_puts_a_file_card_on_the_point_and_set_card_file_changes_it(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let log = events(&view, cx);
    let at = Vec2::new(300.0, 200.0);

    cx.update(|_, cx| view.update(cx, |view, cx| view.add_file_card_at("Notes/Ideas.md".to_owned(), at, cx)));
    paint(&view, cx);
    let board = board_of(&view, cx);
    let Some(card) = board.nodes.last().cloned() else {
        return;
    };
    assert_eq!(card.kind, NodeType::File);
    assert_eq!(card.rect(), Rect::from_center_size(at, crate::interact::FILE_CARD));
    assert_eq!(selected(&view, cx), vec![card.id.clone()]);
    assert_eq!(*log.borrow(), vec!["changed".to_owned()]);

    // A narrowed card, then another file: the part goes, the box and the colour stay.
    let id = card.id.clone();
    cx.update(|_, cx| view.update(cx, |view, cx| view.set_card_subpath(&id, Some("#Plan".to_owned()), cx)));
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            if let Some(node) = view.doc.nodes.iter_mut().find(|node| node.id == id) {
                node.color = Some("3".to_owned());
            }
        })
    });
    let area = rect_of(&view, cx, &id);
    cx.update(|_, cx| view.update(cx, |view, cx| view.set_card_file(&id, "Notes/Other.md".to_owned(), cx)));
    paint(&view, cx);
    let node = board_of(&view, cx).node(&id).cloned();
    assert_eq!(node.as_ref().and_then(|node| node.file.clone()).as_deref(), Some("Notes/Other.md"));
    assert_eq!(node.as_ref().and_then(|node| node.subpath.clone()), None, "the part is dropped");
    assert_eq!(node.as_ref().and_then(|node| node.color.clone()).as_deref(), Some("3"), "the colour stays");
    assert_eq!(rect_of(&view, cx, &id), area, "place and size stay");
    assert_eq!(*log.borrow(), vec!["changed".to_owned(); 3], "each change is one step");
}

#[gpui::test]
fn a_text_card_becomes_a_file_card_and_a_group_takes_no_file(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let log = events(&view, cx);

    cx.update(|_, cx| view.update(cx, |view, cx| view.set_card_file(&one, "Notes/Ideas.md".to_owned(), cx)));
    paint(&view, cx);
    let node = board_of(&view, cx).node(&one).cloned();
    assert_eq!(node.as_ref().map(|node| node.kind), Some(NodeType::File));
    assert_eq!(node.and_then(|node| node.text), None, "the text went with the card");
    assert_eq!(log.borrow().len(), 1);

    // The same file twice is nothing, and so is a group.
    cx.update(|_, cx| view.update(cx, |view, cx| view.set_card_file(&one, "Notes/Ideas.md".to_owned(), cx)));
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.doc.nodes.push(frame("Reading"));
            cx.notify();
        })
    });
    cx.update(|_, cx| view.update(cx, |view, cx| view.set_card_file("frame", "Notes/Ideas.md".to_owned(), cx)));
    paint(&view, cx);
    assert_eq!(log.borrow().len(), 1, "no change, no event");
    assert_eq!(board_of(&view, cx).node("frame").map(|node| node.kind), Some(NodeType::Group));
}

#[gpui::test]
fn a_narrowed_file_card_shows_its_part_and_the_text_of_that_part(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(Node {
        subpath: Some("#Plan".to_owned()),
        ..file_card("plan", Rect::from_origin_size(Vec2::ZERO, Vec2::new(300.0, 150.0)), "Notes/Ideas.md")
    });
    doc.nodes.push(Node {
        subpath: Some("#^abc".to_owned()),
        ..file_card("block", Rect::from_origin_size(Vec2::new(0.0, 200.0), Vec2::new(300.0, 150.0)), "Notes/Ideas.md")
    });
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    set_texts(&view, cx, &[("Notes/Ideas.md#Plan", "the plan")]);
    repaint(&view, cx);

    assert_eq!(text_size(&view, cx, "Ideas > Plan"), Some(f32::from(FONT_UI_SMALL)), "the name and the part");
    assert_eq!(text_size(&view, cx, "Ideas > abc"), Some(f32::from(FONT_UI_SMALL)), "the block without its mark");
    assert!(text_size(&view, cx, "the plan").is_some(), "the text comes from the key of the part");
}

#[gpui::test]
fn copying_one_card_omits_incoming_and_outgoing_links(cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    doc.add_edge(&one, &two).unwrap();
    doc.add_edge(&two, &one).unwrap();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    click(&view, cx, at(camera(), Vec2::new(50., 50.)));
    cx.update(|window, cx| view.update(cx, |v, cx| v.rename_group(window, cx)));
    assert_eq!(label_editing(&view, cx), None);
    view.update(cx, |v, cx| v.duplicate_selection(cx));
    let after = board_of(&view, cx);
    assert_eq!(after.nodes.len(), 3);
    assert_eq!(after.edges.len(), 2);
}

#[gpui::test]
fn duplicate_selection_copies_the_cards_and_the_link_between_them(cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    let link = doc.add_edge(&one, &two).unwrap_or_default();
    if let Some(edge) = doc.edges.iter_mut().find(|edge| edge.id == link) {
        edge.label = Some("talks".to_owned());
    }
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    shift_click(&view, cx, at(camera(), Vec2::new(250.0, 50.0)));
    assert_eq!(selected(&view, cx).len(), 2);
    let log = events(&view, cx);
    let before = board_of(&view, cx);

    cx.update(|_, cx| view.update(cx, |view, cx| view.duplicate_selection(cx)));
    paint(&view, cx);
    let board = board_of(&view, cx);
    let copies = selected(&view, cx);
    assert_eq!(copies.len(), 2, "the copies are the selection");
    assert_eq!(board.nodes.len(), 4);
    assert_eq!(board.edges.len(), 2);
    for (source, copy) in [(&one, &copies[0]), (&two, &copies[1])] {
        let from = rect_of(&view, cx, source);
        let shift = Vec2::new(20.0, 20.0);
        assert_eq!(rect_of(&view, cx, copy), Rect::new(from.min + shift, from.max + shift), "20 right and down");
    }
    let copied = board.edges.iter().find(|edge| edge.id != link);
    assert_eq!(copied.and_then(|edge| edge.label.clone()).as_deref(), Some("talks"));
    assert_eq!(*log.borrow(), vec!["changed".to_owned()]);

    keys(&view, cx, "secondary-z");
    assert_eq!(board_of(&view, cx), before, "one step takes every copy away");
}

#[gpui::test]
fn selected_cards_names_each_kind_and_groups_lists_every_group(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(frame("Reading"));
    doc.nodes.push(card("text", Rect::from_origin_size(Vec2::new(0.0, 300.0), Vec2::new(200.0, 100.0)), "hello"));
    doc.nodes.push(Node {
        subpath: Some("#Plan".to_owned()),
        ..file_card("file", Rect::from_origin_size(Vec2::new(300.0, 300.0), Vec2::new(200.0, 100.0)), "Notes/Ideas.md")
    });
    doc.nodes.push(link(
        "page",
        Rect::from_origin_size(Vec2::new(600.0, 300.0), Vec2::new(200.0, 100.0)),
        "https://example.org/a",
    ));
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    click(&view, cx, at(camera(), Vec2::new(100.0, 100.0)));
    keys(&view, cx, "secondary-a");
    let cards = cards_of(&view, cx);
    assert_eq!(cards.len(), 4, "every card, in the order of the document");
    let kinds: Vec<NodeType> = cards.iter().map(|card| card.kind).collect();
    assert_eq!(kinds, vec![NodeType::Group, NodeType::Text, NodeType::File, NodeType::Link]);
    assert_eq!(cards.first().map(|card| card.id.clone()), Some("frame".to_owned()));
    assert_eq!(cards.get(1).and_then(|card| card.text.clone()).as_deref(), Some("hello"));
    assert_eq!(cards.get(2).and_then(|card| card.file.clone()).as_deref(), Some("Notes/Ideas.md"));
    assert_eq!(cards.get(2).and_then(|card| card.subpath.clone()).as_deref(), Some("#Plan"));
    assert_eq!(cards.get(3).and_then(|card| card.url.clone()).as_deref(), Some("https://example.org/a"));

    let groups = view.read_with(cx, |view, _| view.groups());
    assert_eq!(groups, vec![("frame".to_owned(), "Reading".to_owned())]);
}

#[gpui::test]
fn jump_to_selects_a_card_alone_and_shows_it(cx: &mut TestAppContext) {
    let (doc, one, two) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    click(&view, cx, at(camera(), Vec2::new(250.0, 50.0)));
    assert_eq!(selected(&view, cx), vec![two.clone()]);

    cx.update(|_, cx| view.update(cx, |view, cx| view.jump_to(&one, cx)));
    paint(&view, cx);
    assert_eq!(selected(&view, cx), vec![one.clone()], "the card alone");
    assert!(same_camera(camera_of(&view, cx), fit_of(rect_of(&view, cx, &one))), "and shown in the whole view");

    // An id that no card has changes neither the selection nor the camera.
    let before = camera_of(&view, cx);
    cx.update(|_, cx| view.update(cx, |view, cx| view.jump_to("gone", cx)));
    assert_eq!(selected(&view, cx), vec![one]);
    assert!(same_camera(camera_of(&view, cx), before));
}

#[gpui::test]
fn a_read_only_board_changes_nothing_but_jumps_and_opens(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(frame("Reading"));
    doc.nodes.push(card("text", Rect::from_origin_size(Vec2::new(0.0, 300.0), Vec2::new(200.0, 100.0)), "hello"));
    doc.nodes.push(link(
        "page",
        Rect::from_origin_size(Vec2::new(300.0, 200.0), Vec2::new(200.0, 100.0)),
        "https://example.org",
    ));
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    set(&view, cx, BoardSettings { read_only: true, ..plain() });
    let log = events(&view, cx);
    let before = board_of(&view, cx);

    click(&view, cx, at(camera(), Vec2::new(100.0, 100.0)));
    keys(&view, cx, "secondary-a");
    cx.update(|window, cx| view.update(cx, |view, cx| view.create_group(Vec2::new(400.0, 400.0), window, cx)));
    cx.update(|window, cx| view.update(cx, |view, cx| view.rename_group(window, cx)));
    cx.update(|window, cx| {
        view.update(cx, |v, cx| {
            v.edit_card(window, cx);
            v.add_card_at(Vec2::ZERO, window, cx);
            v.add_file_card("Notes/Ideas.md".to_owned(), cx);
        })
    });
    cx.update(|_, cx| view.update(cx, |view, cx| view.add_file_card_at("Notes/Ideas.md".to_owned(), Vec2::ZERO, cx)));
    cx.update(|_, cx| view.update(cx, |view, cx| view.add_web_card("example.org", Vec2::ZERO, cx)));
    cx.update(|_, cx| view.update(cx, |view, cx| view.set_card_file("text", "Notes/Ideas.md".to_owned(), cx)));
    cx.update(|_, cx| view.update(cx, |view, cx| view.set_card_subpath("text", Some("#Plan".to_owned()), cx)));
    cx.update(|_, cx| view.update(cx, |view, cx| view.set_card_url("page", "https://other.org", cx)));
    cx.update(|_, cx| view.update(cx, |view, cx| view.duplicate_selection(cx)));
    paint(&view, cx);

    assert_eq!(board_of(&view, cx), before, "a read-only board changes nothing");
    assert_eq!(steps(&view, cx), (false, false));
    assert!(log.borrow().is_empty());
    assert_eq!(label_editing(&view, cx), None, "no field opens on a read-only board");

    // Looking at a card and opening a page still work.
    cx.update(|_, cx| view.update(cx, |view, cx| view.jump_to("page", cx)));
    paint(&view, cx);
    assert_eq!(selected(&view, cx), vec!["page".to_owned()]);
    let shown = camera_of(&view, cx);
    double_click(&view, cx, at(shown, Vec2::new(400.0, 250.0)));
    assert_eq!(*log.borrow(), vec!["open url https://example.org".to_owned()]);
}

#[gpui::test]
fn a_call_that_changes_nothing_says_nothing(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let log = events(&view, cx);

    // Nothing selected, nothing to copy.
    cx.update(|_, cx| view.update(cx, |view, cx| view.duplicate_selection(cx)));
    // A text card has no address, and no card has this id.
    cx.update(|_, cx| view.update(cx, |view, cx| view.set_card_url(&one, "example.org", cx)));
    cx.update(|_, cx| view.update(cx, |view, cx| view.set_card_subpath("gone", Some("#Plan".to_owned()), cx)));
    paint(&view, cx);

    assert!(log.borrow().is_empty());
    assert_eq!(steps(&view, cx), (false, false));
}
