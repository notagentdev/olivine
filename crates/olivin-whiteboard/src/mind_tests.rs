//! Headless tests of `mind.rs`, by the helpers of `ui_tests`.

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use olivin_canvas::Shape;

use super::*;
use crate::mind::{Mark, marks};
use crate::ui_tests::*;

/// A root of 160 by 60 at (0, 0) with the children `texts`, laid out: by id, the root first.
fn map(texts: &[&str]) -> (CanvasDoc, Vec<String>) {
    let mut doc = CanvasDoc::default();
    let root = doc.add_text_node(Rect::from_origin_size(Vec2::ZERO, Vec2::new(160.0, 60.0)), "root");
    doc.set_mind_root(&root, true);
    let mut ids = vec![root.clone()];
    for text in texts {
        ids.push(doc.add_mind_child(&root, None, text).unwrap());
    }
    doc.layout_mind_map(&root);
    (doc, ids)
}

fn text(doc: &CanvasDoc, id: &str) -> String {
    doc.node(id).and_then(|node| node.text.clone()).unwrap_or_default()
}

fn child_texts(doc: &CanvasDoc, id: &str) -> Vec<String> {
    doc.mind_children(id).into_iter().map(|child| text(doc, child)).collect()
}

fn pos(world: Vec2) -> Point<Pixels> {
    at(camera(), world)
}

/// Gives the board the keys with a press on the empty board, then selects `id` alone.
fn select(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext, id: &str) {
    click(view, cx, point(px(5.0), px(595.0)));
    view.update(cx, |view, cx| {
        view.selected = vec![id.to_owned()];
        cx.notify();
    });
    paint(view, cx);
}

fn hover(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext, world: Vec2) {
    cx.simulate_mouse_move(pos(world), None, Modifiers::none());
    paint(view, cx);
}

#[gpui::test]
fn a_map_is_written_by_tool_tab_and_enter_and_undone_back_to_an_empty_board(cx: &mut TestAppContext) {
    let (view, cx) = open(CanvasDoc::default(), cx);
    place(&view, cx, camera());
    view.update(cx, |view, cx| view.set_tool(Tool::MindMap, cx));
    click(&view, cx, pos(Vec2::ZERO));
    let board = board_of(&view, cx);
    let [root] = board.nodes.as_slice() else {
        panic!("one root: {:?}", board.nodes);
    };
    let root = root.id.clone();
    assert!(board.in_mind_map(&root) && board.node(&root).unwrap().shape() == Shape::Pill);
    assert_eq!(editing(&view, cx), Some((root.clone(), "Central topic".to_owned())));
    assert_eq!(view.read_with(cx, |view, _| view.tool), Tool::Select, "the tool goes back after one card");

    cx.simulate_input("Topic");
    paint(&view, cx);
    keys(&view, cx, "tab");
    cx.simulate_input("a");
    paint(&view, cx);
    keys(&view, cx, "enter");
    assert!(editing(&view, cx).is_none(), "enter ends the writing");
    keys(&view, cx, "enter");
    cx.simulate_input("b");
    paint(&view, cx);
    keys(&view, cx, "enter");

    let board = board_of(&view, cx);
    assert_eq!(text(&board, &root), "Topic", "the root text was replaced as a whole");
    assert_eq!(child_texts(&board, &root), ["a", "b"]);
    let children: Vec<String> = board.mind_children(&root).into_iter().map(str::to_owned).collect();
    let (a, b) = (&children[0], &children[1]);
    let (ra, rb, rr) =
        (board.node(a).unwrap().rect(), board.node(b).unwrap().rect(), board.node(&root).unwrap().rect());
    assert_eq!(ra.min.x, rr.max.x + 60.0);
    assert_eq!(rb.min.y - ra.max.y, 28.0);
    assert!(ra.width() >= 80.0 && ra.height() >= 40.0 && rr.width() <= 280.0);
    assert_eq!(selected(&view, cx), std::slice::from_ref(b));

    for (key, to) in [("up", a), ("left", &root), ("right", a), ("down", b), ("down", b)] {
        keys(&view, cx, key);
        assert_eq!(selected(&view, cx), std::slice::from_ref(to), "{key}");
    }
    assert_eq!(board_of(&view, cx), board, "the arrows change nothing");

    for _ in 0..6 {
        keys(&view, cx, "secondary-z");
    }
    assert!(board_of(&view, cx).nodes.is_empty(), "six steps back to the empty board");
    assert_eq!(steps(&view, cx), (false, true));
}

#[gpui::test]
fn a_card_keeps_the_width_the_user_gave_it(cx: &mut TestAppContext) {
    let (doc, ids) = map(&["one"]);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    select(&view, cx, &ids[1]);
    for width in [90.0, 500.0] {
        let card = rect_of(&view, cx, &ids[1]);
        drag(&view, cx, pos(card.max), pos(Vec2::new(card.min.x + width, card.max.y)));
        let now = rect_of(&view, cx, &ids[1]).width();
        assert!((now - width).abs() <= 10.0, "{now}");
        cx.update(|window, app| {
            view.update(app, |view, cx| {
                view.doc
                    .set_text(&ids[1], "a text that is long enough to need more than one line of a card of 280 units");
                view.mind_edited(&ids[1], window, cx);
            });
        });
        assert_eq!(rect_of(&view, cx, &ids[1]).width(), now, "the text wraps at the width of the user");
    }
}

#[gpui::test]
fn a_new_card_that_stays_empty_goes_and_leaves_nothing_to_redo(cx: &mut TestAppContext) {
    let (doc, ids) = map(&["a"]);
    let (view, cx) = open(doc.clone(), cx);
    place(&view, cx, camera());
    select(&view, cx, &ids[0]);

    keys(&view, cx, "tab");
    let (new, _) = editing(&view, cx).unwrap();
    assert_eq!(board_of(&view, cx).mind_parent(&new), Some(ids[0].as_str()));
    keys(&view, cx, "escape");
    assert_eq!(board_of(&view, cx), doc);
    assert_eq!(selected(&view, cx), [ids[0].clone()], "the parent is selected again");
    assert_eq!(steps(&view, cx), (false, false));

    // Enter at the root makes a card under it; Enter on the empty card ends it, and it goes.
    keys(&view, cx, "enter");
    assert!(editing(&view, cx).is_some());
    keys(&view, cx, "enter");
    assert!(editing(&view, cx).is_none());
    assert_eq!(board_of(&view, cx), doc);
    assert_eq!(steps(&view, cx), (false, false));
}

#[gpui::test]
fn the_marks_fold_unfold_and_add_by_a_press(cx: &mut TestAppContext) {
    let (mut doc, ids) = map(&["a", "b"]);
    let under = doc.add_mind_child(&ids[1], None, "under").unwrap();
    doc.layout_mind_map(&ids[0]);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    select(&view, cx, &ids[1]);
    let a = rect_of(&view, cx, &ids[1]);
    hover(&view, cx, a.center());

    let fold = Vec2::new(a.max.x + 20.0, a.center().y);
    let add = Vec2::new(a.max.x + 42.0, a.center().y);
    let shown = view.read_with(cx, |view, _| {
        let visible = view.camera().visible_world(view.viewport());
        marks(&view.doc, &view.selected, view.hover_card.as_deref(), 1.0, false, visible)
    });
    assert_eq!(shown, [(ids[1].clone(), Mark::Fold, fold), (ids[1].clone(), Mark::Add, add)]);

    click(&view, cx, pos(fold));
    let board = board_of(&view, cx);
    assert!(board.mind_folded(&ids[1]) && board.node(&under).unwrap().hidden());
    assert_eq!(steps(&view, cx), (true, false), "a fold is one step");
    let shown = view.read_with(cx, |view, _| {
        let visible = view.camera().visible_world(view.viewport());
        marks(&view.doc, &view.selected, None, 1.0, true, visible)
    });
    assert_eq!(shown, [(ids[1].clone(), Mark::Unfold(1), fold)], "the count shows on a read-only board too");

    click(&view, cx, pos(fold));
    assert!(!board_of(&view, cx).node(&under).unwrap().hidden());

    hover(&view, cx, a.center());
    click(&view, cx, pos(add));
    let (new, _) = editing(&view, cx).unwrap();
    assert_eq!(board_of(&view, cx).mind_children(&ids[1]), [under.as_str(), new.as_str()]);
}

#[gpui::test]
fn a_card_let_go_on_a_card_hangs_under_it(cx: &mut TestAppContext) {
    let (doc, ids) = map(&["a", "b", "c"]);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let (a, c) = (rect_of(&view, cx, &ids[1]), rect_of(&view, cx, &ids[3]));
    drag(&view, cx, pos(a.center()), pos(c.center()));
    let board = board_of(&view, cx);
    assert_eq!(board.mind_parent(&ids[1]), Some(ids[3].as_str()));
    assert_eq!(child_texts(&board, &ids[0]), ["b", "c"]);
    assert_eq!(board.node(&ids[1]).unwrap().rect().min.x, board.node(&ids[3]).unwrap().rect().max.x + 60.0);
}

#[gpui::test]
fn a_card_let_go_at_the_other_side_of_the_root_changes_its_side(cx: &mut TestAppContext) {
    let (doc, ids) = map(&["a", "b", "c"]);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let b = rect_of(&view, cx, &ids[2]);
    drag(&view, cx, pos(b.center()), pos(Vec2::new(-200.0, b.center().y)));
    let board = board_of(&view, cx);
    assert_eq!(child_texts(&board, &ids[0]), ["a", "c", "b"], "those at the right first");
    assert_eq!(board.node(&ids[2]).unwrap().rect().max.x, -60.0);
    let edge = board.edges.iter().find(|edge| edge.to_node == ids[2]).unwrap();
    assert_eq!((edge.from_side, edge.to_side), (Some(Side::Left), Some(Side::Right)));
}

#[gpui::test]
fn a_card_let_go_between_its_brothers_takes_that_place(cx: &mut TestAppContext) {
    let (doc, ids) = map(&["a", "b", "c"]);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let (a, b, c) = (rect_of(&view, cx, &ids[1]), rect_of(&view, cx, &ids[2]), rect_of(&view, cx, &ids[3]));
    let between = Vec2::new(c.center().x, (a.max.y + b.min.y) / 2.0);
    drag(&view, cx, pos(c.center()), pos(between));
    let board = board_of(&view, cx);
    assert_eq!(child_texts(&board, &ids[0]), ["a", "c", "b"]);
    assert_eq!(board.node(&ids[1]).unwrap().rect(), a, "a stays first");
    assert_eq!(steps(&view, cx), (true, false), "the move and the order are one step");
}

#[gpui::test]
fn a_card_let_go_on_its_own_branch_goes_back(cx: &mut TestAppContext) {
    let (mut doc, ids) = map(&["a", "b"]);
    let under = doc.add_mind_child(&ids[1], None, "under").unwrap();
    doc.layout_mind_map(&ids[0]);
    let (view, cx) = open(doc.clone(), cx);
    place(&view, cx, camera());
    let (a, below) = (rect_of(&view, cx, &ids[1]), rect_of(&view, cx, &under));
    drag(&view, cx, pos(a.center()), pos(below.center()));
    let board = board_of(&view, cx);
    for id in doc.nodes.iter().map(|node| node.id.as_str()) {
        assert_eq!(board.node(id).unwrap().rect(), doc.node(id).unwrap().rect(), "{id} is back");
    }
    assert_eq!(board.mind_parent(&under), Some(ids[1].as_str()));
}

#[gpui::test]
fn a_text_card_let_go_on_a_card_of_a_map_joins_it(cx: &mut TestAppContext) {
    let (mut doc, ids) = map(&["a"]);
    let plain = doc.add_text_node(Rect::from_origin_size(Vec2::new(0.0, 200.0), Vec2::new(100.0, 60.0)), "plain");
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let a = rect_of(&view, cx, &ids[1]);
    drag(&view, cx, pos(Vec2::new(50.0, 230.0)), pos(a.center()));
    let board = board_of(&view, cx);
    assert_eq!(board.mind_parent(&plain), Some(ids[1].as_str()));
    assert_eq!(board.node(&plain).unwrap().color, board.node(&ids[1]).unwrap().color, "the colour of its branch");
}

#[gpui::test]
fn deleting_a_card_takes_its_branch_and_puts_the_rest_in_order(cx: &mut TestAppContext) {
    let (mut doc, ids) = map(&["a", "b"]);
    let under = doc.add_mind_child(&ids[1], None, "under").unwrap();
    doc.layout_mind_map(&ids[0]);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    select(&view, cx, &ids[1]);
    let before = board_of(&view, cx);
    keys(&view, cx, "delete");
    let board = board_of(&view, cx);
    assert!(board.node(&ids[1]).is_none() && board.node(&under).is_none());
    let (b, root) = (board.node(&ids[2]).unwrap().rect(), board.node(&ids[0]).unwrap().rect());
    assert_eq!(b.center().y, root.center().y, "the one card left stands at the middle of the root");
    keys(&view, cx, "secondary-z");
    assert_eq!(board_of(&view, cx), before, "one step");
}

#[gpui::test]
fn tab_in_an_ordinary_card_being_written_is_the_editor_s(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    double_click(&view, cx, pos(Vec2::new(50.0, 50.0)));
    keys(&view, cx, "tab");
    assert_eq!(editing(&view, cx).map(|(id, _)| id), Some(one.clone()), "still written");
    let board = board_of(&view, cx);
    assert!(!board.in_mind_map(&one) && board.nodes.len() == 2);

    // Selected and not written, Tab makes it a root with a first card, as one step.
    keys(&view, cx, "escape");
    select(&view, cx, &one);
    let before = board_of(&view, cx);
    keys(&view, cx, "tab");
    let (first, _) = editing(&view, cx).unwrap();
    assert_eq!(board_of(&view, cx).mind_parent(&first), Some(one.as_str()));
    keys(&view, cx, "escape");
    assert_eq!(board_of(&view, cx), before, "left empty, the card is an ordinary one again");
    keys(&view, cx, "tab");
    cx.simulate_input("x");
    keys(&view, cx, "enter");
    assert!(board_of(&view, cx).node(&one).unwrap().is_mind_root());
}

#[gpui::test]
fn the_text_of_a_root_fits_between_its_round_ends_and_the_view_follows_a_new_card(cx: &mut TestAppContext) {
    let (view, cx) = open(CanvasDoc::default(), cx);
    place(&view, cx, camera());
    click(&view, cx, pos(Vec2::new(0.0, 200.0)));
    keys(&view, cx, "m");
    click(&view, cx, pos(Vec2::ZERO));
    cx.simulate_input("A root with a rather long text that has to wrap more than once in its card");
    keys(&view, cx, "enter");
    let root = selected(&view, cx).remove(0);
    let rect = rect_of(&view, cx, &root);
    let room = crate::shapes::text_area(Shape::Pill, rect, 1.0);
    assert!(room.width() >= 200.0 && room.height() >= 50.0, "{rect:?} leaves {room:?}");
    for _ in 0..8 {
        keys(&view, cx, "tab");
        cx.simulate_input("deeper and deeper");
        paint(&view, cx);
        let (id, _) = editing(&view, cx).unwrap();
        let card = rect_of(&view, cx, &id);
        let seen = view.read_with(cx, |view, _| view.camera().visible_world(view.viewport()));
        assert!(seen.contains(card.min) && seen.contains(card.max), "{card:?} in {seen:?}");
    }
}

#[gpui::test]
fn a_read_only_board_changes_no_map(cx: &mut TestAppContext) {
    let (doc, ids) = map(&["a"]);
    let (view, cx) = open(doc.clone(), cx);
    view.update(cx, |view, cx| view.set_settings(BoardSettings { read_only: true, ..Default::default() }, cx));
    place(&view, cx, camera());
    select(&view, cx, &ids[1]);
    let a = rect_of(&view, cx, &ids[1]);
    hover(&view, cx, a.center());
    keys(&view, cx, "tab");
    keys(&view, cx, "enter");
    click(&view, cx, pos(Vec2::new(a.max.x + 20.0, a.center().y)));
    view.update(cx, |view, cx| view.set_tool(Tool::MindMap, cx));
    click(&view, cx, pos(Vec2::new(0.0, 300.0)));
    assert_eq!(board_of(&view, cx), doc);
    assert!(editing(&view, cx).is_none());
    assert_eq!(steps(&view, cx), (false, false));
}
