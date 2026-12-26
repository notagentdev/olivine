//! Links on the board, headless: a press, a drag and a key on a real window,
//! with the document, the selection and the undo steps they leave behind.

use gpui::{Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext};

use super::*;
use crate::ui_tests::*;

/// The selected links as the view has them.
fn links_of(view: &Entity<WhiteboardView>, cx: &TestAppContext) -> Vec<String> {
    view.read_with(cx, |view, _| view.selected_links())
}

/// The direction of the selected links.
fn direction_of(view: &Entity<WhiteboardView>, cx: &TestAppContext) -> Option<LinkDirection> {
    view.read_with(cx, |view, _| view.link_direction())
}

/// The label of the link `id`.
fn label_of(view: &Entity<WhiteboardView>, cx: &TestAppContext, id: &str) -> Option<String> {
    view.read_with(cx, |view, _| view.doc.edges.iter().find(|link| link.id == id).and_then(|link| link.label.clone()))
}

/// The open label field: the link it writes and the text the editor holds.
fn label_editing(view: &Entity<WhiteboardView>, cx: &TestAppContext) -> Option<(String, String)> {
    view.read_with(cx, |view, cx| {
        let label = view.label_edit.as_ref()?;
        Some((label.edge.clone(), label.editor.read(cx).text().to_owned()))
    })
}

/// A link from the right side of `from` to the left side of `to`, so its curve
/// runs straight between them at the middle of their heights.
fn across(doc: &mut CanvasDoc, from: &str, to: &str) -> String {
    let id = doc.add_edge(from, to).expect("a link between two cards");
    if let Some(link) = doc.edges.iter_mut().find(|link| link.id == id) {
        link.from_side = Some(Side::Right);
        link.to_side = Some(Side::Left);
    }
    id
}

/// A link from the bottom of `from` to the top of `to`, so it does not cross
/// the links that run from side to side.
fn upright(doc: &mut CanvasDoc, from: &str, to: &str) -> String {
    let id = doc.add_edge(from, to).expect("a link between two cards");
    if let Some(link) = doc.edges.iter_mut().find(|link| link.id == id) {
        link.from_side = Some(Side::Bottom);
        link.to_side = Some(Side::Top);
    }
    id
}

/// Cards of the same height, left to right from `0`.
fn row(doc: &mut CanvasDoc, count: usize) -> Vec<String> {
    (0..count).map(|index| doc.add_text_node(rect_at(index as f32 * 200.0, 0.0), "card")).collect()
}

fn rect_at(x: f32, y: f32) -> Rect {
    Rect::from_origin_size(Vec2::new(x, y), Vec2::new(100.0, 100.0))
}

/// Three cards in a row with a link between each neighbour, and a fourth below
/// the first with a link of its own, so a card can have two links.
fn chain() -> (CanvasDoc, Vec<String>, Vec<String>) {
    let mut doc = CanvasDoc::default();
    let mut cards = row(&mut doc, 3);
    let below = doc.add_text_node(rect_at(0.0, 200.0), "card");
    let (one, two, three) = (cards[0].clone(), cards[1].clone(), cards[2].clone());
    let links = vec![across(&mut doc, &one, &two), across(&mut doc, &two, &three), upright(&mut doc, &one, &below)];
    cards.push(below);
    (doc, cards, links)
}

#[gpui::test]
fn a_click_on_a_link_selects_it_and_lets_the_cards_go(cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    let link = across(&mut doc, &one, &two);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    assert_eq!(selected(&view, cx), vec![one], "the card is selected first");

    click(&view, cx, at(camera(), Vec2::new(150.0, 50.0)));
    assert_eq!(links_of(&view, cx), vec![link]);
    assert!(selected(&view, cx).is_empty(), "the card is let go");
}

#[gpui::test]
fn shift_adds_a_second_link_and_takes_it_out_again(cx: &mut TestAppContext) {
    let (doc, _, links) = chain();
    let (first, second) = (links[0].clone(), links[1].clone());
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    click(&view, cx, at(camera(), Vec2::new(150.0, 50.0)));
    assert_eq!(links_of(&view, cx), vec![first.clone()]);
    shift_click(&view, cx, at(camera(), Vec2::new(350.0, 50.0)));
    assert_eq!(links_of(&view, cx), vec![first.clone(), second]);
    shift_click(&view, cx, at(camera(), Vec2::new(150.0, 50.0)));
    assert_eq!(links_of(&view, cx), vec![links[1].clone()], "shift takes the link it hits out again");
}

#[gpui::test]
fn a_click_on_a_card_or_on_the_empty_board_lets_the_links_go(cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    across(&mut doc, &one, &two);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    click(&view, cx, at(camera(), Vec2::new(150.0, 50.0)));
    assert_eq!(links_of(&view, cx).len(), 1);
    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    assert!(links_of(&view, cx).is_empty(), "a card lets the links go");
    assert_eq!(selected(&view, cx), vec![one]);

    click(&view, cx, at(camera(), Vec2::new(150.0, 50.0)));
    click(&view, cx, at(camera(), Vec2::new(300.0, 200.0)));
    assert!(links_of(&view, cx).is_empty(), "the empty board lets the links go");
    assert!(selected(&view, cx).is_empty(), "and the cards too");
}

#[gpui::test]
fn a_card_wins_over_the_link_that_runs_under_it(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    let one = doc.add_text_node(rect_at(0.0, 0.0), "one");
    let two = doc.add_text_node(rect_at(400.0, 0.0), "two");
    across(&mut doc, &one, &two);
    // Sits on the curve, halfway between the two cards.
    let over = doc.add_text_node(rect_at(150.0, 0.0), "over");
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    click(&view, cx, at(camera(), Vec2::new(200.0, 50.0)));
    assert_eq!(selected(&view, cx), vec![over], "the card under the pointer");
    assert!(links_of(&view, cx).is_empty(), "the link is not hit through it");

    click(&view, cx, at(camera(), Vec2::new(350.0, 50.0)));
    assert_eq!(links_of(&view, cx).len(), 1, "past the card the curve is the link");
}

#[gpui::test]
fn deleting_a_selected_link_takes_the_link_and_no_card(cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    let link = across(&mut doc, &one, &two);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let log = events(&view, cx);

    click(&view, cx, at(camera(), Vec2::new(150.0, 50.0)));
    keys(&view, cx, "delete");

    let board = board_of(&view, cx);
    assert!(board.edges.is_empty(), "the link is gone");
    assert_eq!(board.nodes.len(), 2, "no card is");
    assert_eq!(steps(&view, cx), (true, false));
    assert_eq!(*log.borrow(), vec!["changed".to_owned()]);

    keys(&view, cx, "secondary-z");
    let board = board_of(&view, cx);
    assert_eq!(board.edges.len(), 1);
    assert_eq!(board.edges[0].id, link);
}

#[gpui::test]
fn deleting_a_link_and_a_card_takes_both_and_the_links_of_that_card(cx: &mut TestAppContext) {
    let (doc, cards, links) = chain();
    let (one, two, three, below) = (cards[0].clone(), cards[1].clone(), cards[2].clone(), cards[3].clone());
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    shift_click(&view, cx, at(camera(), Vec2::new(350.0, 50.0)));
    assert_eq!(selected(&view, cx), vec![one.clone()], "shift keeps the card selected");
    assert_eq!(links_of(&view, cx), vec![links[1].clone()]);

    keys(&view, cx, "delete");
    let board = board_of(&view, cx);
    assert!(board.edges.is_empty(), "the selected link and the two on the card are gone");
    let left: Vec<String> = board.nodes.iter().map(|node| node.id.clone()).collect();
    assert_eq!(left, vec![two, three, below], "the other cards stay");

    keys(&view, cx, "secondary-z");
    let board = board_of(&view, cx);
    assert_eq!(board.nodes.len(), 4);
    assert_eq!(board.edges.len(), 3, "one undo takes all of it back");
}

#[gpui::test]
fn select_all_selects_the_cards_and_no_link(cx: &mut TestAppContext) {
    let (doc, cards, _) = chain();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    click(&view, cx, at(camera(), Vec2::new(150.0, 50.0)));
    assert_eq!(links_of(&view, cx).len(), 1);
    keys(&view, cx, "secondary-a");
    assert_eq!(selected(&view, cx), cards);
    assert!(links_of(&view, cx).is_empty(), "a link is not a card");
}

#[gpui::test]
fn hovering_reveals_handles_and_dragging_the_start_keeps_the_destination(cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    let three = doc.add_text_node(rect_at(0., 200.), "three");
    let id = across(&mut doc, &one, &two);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    cx.simulate_mouse_move(at(camera(), Vec2::new(150., 50.)), None, Modifiers::none());
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.hover.clone()), Some(id));
    assert!(links_of(&view, cx).is_empty());
    drag(&view, cx, at(camera(), Vec2::new(100., 50.)), at(camera(), Vec2::new(50., 290.)));
    let doc = board_of(&view, cx);
    let edge = &doc.edges[0];
    assert_eq!(edge.from_node, three);
    assert_eq!(edge.from_side, Some(Side::Bottom));
    assert_eq!(edge.to_node, two);
}

#[gpui::test]
fn dragging_the_end_of_a_link_moves_that_end_to_the_card_under_it(cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    let three = doc.add_text_node(rect_at(200.0, 200.0), "three");
    let link = across(&mut doc, &one, &two);
    if let Some(edge) = doc.edges.iter_mut().find(|edge| edge.id == link) {
        edge.label = Some("talks".to_owned());
        edge.color = Some("#aabbcc".to_owned());
        edge.from_end = Some(End::Arrow);
    }
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    // The finish handle sits on the left of the second card; the third card is
    // below it, its left side nearest.
    drag(&view, cx, at(camera(), Vec2::new(200.0, 50.0)), at(camera(), Vec2::new(210.0, 250.0)));

    let board = board_of(&view, cx);
    let link = board.edges.first().expect("the link is still there");
    assert_eq!(link.to_node, three, "the end went to the card under the pointer");
    assert_eq!(link.to_side, Some(Side::Left), "at the side nearest the pointer");
    assert_eq!(link.from_node, one, "the other end stays");
    assert_eq!(link.from_side, Some(Side::Right));
    assert_eq!(link.label.as_deref(), Some("talks"), "the label stays");
    assert_eq!(link.color.as_deref(), Some("#aabbcc"), "the colour stays");
    assert_eq!(link.from_end, Some(End::Arrow), "the direction stays");
    assert_eq!(steps(&view, cx), (true, false), "one step");

    keys(&view, cx, "secondary-z");
    let board = board_of(&view, cx);
    assert_eq!(board.edges[0].to_node, two);
}

#[gpui::test]
fn dragging_an_end_to_the_empty_board_takes_the_link_away(cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    across(&mut doc, &one, &two);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    drag(&view, cx, at(camera(), Vec2::new(200.0, 50.0)), at(camera(), Vec2::new(500.0, 250.0)));
    assert!(board_of(&view, cx).edges.is_empty(), "the link went with the end");
    assert!(links_of(&view, cx).is_empty(), "and is no longer selected");

    keys(&view, cx, "secondary-z");
    assert_eq!(board_of(&view, cx).edges.len(), 1);
}

#[gpui::test]
fn a_click_on_an_end_beside_the_card_keeps_the_link(cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    across(&mut doc, &one, &two);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let before = board_of(&view, cx);
    let beside = at(camera(), Vec2::new(197.0, 50.0));
    drag(&view, cx, beside, beside);
    assert_eq!(board_of(&view, cx), before);
}

#[gpui::test]
fn dragging_an_end_onto_the_card_of_its_other_end_changes_nothing(cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    let link = across(&mut doc, &one, &two);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let before = board_of(&view, cx);
    let log = events(&view, cx);

    drag(&view, cx, at(camera(), Vec2::new(200.0, 50.0)), at(camera(), Vec2::new(50.0, 50.0)));

    let board = board_of(&view, cx);
    assert_eq!(board.edges.len(), 1);
    assert_eq!(board.edges[0], *before.edges.first().expect("the link before the drag"));
    assert_eq!(board.edges[0].id, link);
    assert_eq!(steps(&view, cx), (false, false), "no step");
    assert!(log.borrow().is_empty(), "and nothing to say");
}

#[gpui::test]
fn a_port_drag_released_on_the_empty_board_leaves_a_linked_card_there(cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    across(&mut doc, &one, &two);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    assert_eq!(selected(&view, cx), vec![one.clone()], "the ports of one card only");
    let before = board_of(&view, cx);
    let log = events(&view, cx);

    drag(&view, cx, at(camera(), Vec2::new(100.0, 50.0)), at(camera(), Vec2::new(500.0, 250.0)));

    let board = board_of(&view, cx);
    assert_eq!(board.nodes.len(), 3, "a card is there");
    let card = board.nodes.last().expect("the new card is on top");
    assert_eq!(card.rect().center(), Vec2::new(500.0, 250.0), "its middle at the pointer");
    assert_eq!(card.rect().size(), interact::NEW_CARD, "the size a double click makes");
    assert_eq!(board.edges.len(), 2);
    let fresh = board.edges.last().expect("a link to the new card");
    assert_eq!(fresh.from_node, one);
    assert_eq!(fresh.from_side, Some(Side::Right));
    assert_eq!(fresh.to_node, card.id);
    assert_eq!(selected(&view, cx), vec![card.id.clone()], "the new card is the selection");
    assert_eq!(editing(&view, cx), Some((card.id.clone(), String::new())), "and ready to be written");
    assert_eq!(*log.borrow(), vec!["changed".to_owned()], "one step, one word");
    assert_eq!(steps(&view, cx), (true, false));

    keys(&view, cx, "escape");
    keys(&view, cx, "secondary-z");
    assert_eq!(board_of(&view, cx), before, "one undo takes the card and its link away");
}

#[gpui::test]
fn a_double_click_on_a_link_opens_its_label_and_enter_writes_it(cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    let link = across(&mut doc, &one, &two);
    if let Some(edge) = doc.edges.iter_mut().find(|edge| edge.id == link) {
        edge.label = Some("talks".to_owned());
    }
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let log = events(&view, cx);

    double_click(&view, cx, at(camera(), Vec2::new(150.0, 50.0)));
    assert_eq!(label_editing(&view, cx), Some((link.clone(), "talks".to_owned())), "the field holds the label");
    assert!(log.borrow().is_empty(), "opening it changes nothing");

    keys(&view, cx, "space");
    keys(&view, cx, "about");
    keys(&view, cx, "enter");
    assert_eq!(label_of(&view, cx, &link).as_deref(), Some("talks about"));
    assert_eq!(label_editing(&view, cx), None, "enter ends the field");
    assert_eq!(*log.borrow(), vec!["changed".to_owned()]);
    assert_eq!(steps(&view, cx), (true, false));
}

#[gpui::test]
fn escape_and_a_click_elsewhere_keep_the_text_that_was_typed(cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    let link = across(&mut doc, &one, &two);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    double_click(&view, cx, at(camera(), Vec2::new(150.0, 50.0)));
    keys(&view, cx, "first");
    keys(&view, cx, "escape");
    assert_eq!(label_of(&view, cx, &link).as_deref(), Some("first"), "escape keeps it");

    double_click(&view, cx, at(camera(), Vec2::new(150.0, 50.0)));
    keys(&view, cx, "second");
    keys(&view, cx, "space");
    keys(&view, cx, "click");
    click(&view, cx, at(camera(), Vec2::new(400.0, 300.0)));
    assert_eq!(label_of(&view, cx, &link).as_deref(), Some("firstsecond click"), "a click elsewhere keeps it too");
    assert_eq!(label_editing(&view, cx), None);
}

#[gpui::test]
fn a_label_of_only_white_space_takes_the_label_away(cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    let link = across(&mut doc, &one, &two);
    if let Some(edge) = doc.edges.iter_mut().find(|edge| edge.id == link) {
        edge.label = Some("old".to_owned());
    }
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    double_click(&view, cx, at(camera(), Vec2::new(150.0, 50.0)));
    keys(&view, cx, "backspace backspace backspace");
    keys(&view, cx, "space space");
    keys(&view, cx, "enter");
    assert_eq!(label_of(&view, cx, &link), None, "white space is no label");
}

#[gpui::test]
fn the_label_of_two_selected_links_is_not_edited_and_remove_label_takes_it_off(cx: &mut TestAppContext) {
    let (doc, _, links) = chain();
    let (first, second) = (links[0].clone(), links[1].clone());
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    view.update(cx, |view, cx| {
        for link in view.doc.edges.iter_mut() {
            if link.id == first || link.id == second {
                link.label = Some("talks".to_owned());
            }
        }
        cx.notify();
    });
    paint(&view, cx);

    click(&view, cx, at(camera(), Vec2::new(150.0, 50.0)));
    shift_click(&view, cx, at(camera(), Vec2::new(350.0, 50.0)));
    assert_eq!(links_of(&view, cx).len(), 2);

    let log = events(&view, cx);
    cx.update(|window, cx| view.update(cx, |view, cx| view.edit_label(window, cx)));
    paint(&view, cx);
    assert_eq!(label_editing(&view, cx), None, "two links leave no one label to write");
    assert!(log.borrow().is_empty(), "and nothing to say");

    cx.update(|_, cx| view.update(cx, |view, cx| view.remove_label(cx)));
    paint(&view, cx);
    assert_eq!(label_of(&view, cx, &first), None);
    assert_eq!(label_of(&view, cx, &second), None);
    assert_eq!(*log.borrow(), vec!["changed".to_owned()], "one step for both");

    cx.update(|_, cx| view.update(cx, |view, cx| view.remove_label(cx)));
    assert_eq!(*log.borrow(), vec!["changed".to_owned()], "a second call has nothing to take away");
}

#[gpui::test]
fn the_direction_of_a_link_is_written_into_both_of_its_ends(cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    let link = across(&mut doc, &one, &two);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let log = events(&view, cx);

    click(&view, cx, at(camera(), Vec2::new(150.0, 50.0)));
    assert_eq!(direction_of(&view, cx), Some(LinkDirection::Forward), "an arrow at its end is the default");

    let ends = |view: &Entity<WhiteboardView>, cx: &TestAppContext| {
        view.read_with(cx, |view, _| {
            let edge = view.doc.edges.iter().find(|edge| edge.id == link).expect("the link");
            (edge.from_end, edge.to_end)
        })
    };
    for (wanted, ends_of_doc) in [
        (LinkDirection::Both, (Some(End::Arrow), Some(End::Arrow))),
        (LinkDirection::None, (Some(End::None), Some(End::None))),
        (LinkDirection::Forward, (Some(End::None), Some(End::Arrow))),
    ] {
        cx.update(|_, cx| view.update(cx, |view, cx| view.set_link_direction(wanted, cx)));
        assert_eq!(ends(&view, cx), ends_of_doc, "{wanted:?} is written into both ends");
        assert_eq!(direction_of(&view, cx), Some(wanted), "and read back from them");
    }
    assert_eq!(log.borrow().len(), 3, "one word per change");
    let steps_before = steps(&view, cx);
    cx.update(|_, cx| view.update(cx, |view, cx| view.set_link_direction(LinkDirection::Forward, cx)));
    assert_eq!(log.borrow().len(), 3, "a call that changes nothing says nothing");
    assert_eq!(steps(&view, cx), steps_before, "and makes no step");
}

#[gpui::test]
fn the_direction_of_the_links_is_their_own_only_when_they_agree(cx: &mut TestAppContext) {
    let (doc, _, links) = chain();
    let (first, second) = (links[0].clone(), links[1].clone());
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    assert_eq!(direction_of(&view, cx), None, "no link selected, no direction");
    click(&view, cx, at(camera(), Vec2::new(150.0, 50.0)));
    assert_eq!(direction_of(&view, cx), Some(LinkDirection::Forward));

    shift_click(&view, cx, at(camera(), Vec2::new(350.0, 50.0)));
    assert_eq!(direction_of(&view, cx), Some(LinkDirection::Forward), "two that agree");

    cx.update(|_, cx| view.update(cx, |view, cx| view.set_link_direction(LinkDirection::Both, cx)));
    assert_eq!(direction_of(&view, cx), Some(LinkDirection::Both), "both of them");
    // Give one of them its own direction back.
    view.update(cx, |view, cx| {
        if let Some(edge) = view.doc.edges.iter_mut().find(|edge| edge.id == first) {
            edge.from_end = Some(End::None);
            edge.to_end = Some(End::None);
        }
        let _ = second;
        cx.notify();
    });
    paint(&view, cx);
    assert_eq!(direction_of(&view, cx), None, "two that differ have none");
}

#[gpui::test]
fn the_colour_of_a_card_and_a_link_is_set_together(cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    let link = across(&mut doc, &one, &two);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    shift_click(&view, cx, at(camera(), Vec2::new(150.0, 50.0)));
    let log = events(&view, cx);
    let colours = |view: &Entity<WhiteboardView>, cx: &TestAppContext| {
        view.read_with(cx, |view, _| {
            let card = view.doc.node(&one).and_then(|node| node.color.clone());
            let link = view.doc.edges.iter().find(|edge| edge.id == link).and_then(|edge| edge.color.clone());
            (card, link)
        })
    };

    for (wanted, both) in [
        (Some("3".to_owned()), (Some("3".to_owned()), Some("3".to_owned()))),
        (Some("#aabbcc".to_owned()), (Some("#aabbcc".to_owned()), Some("#aabbcc".to_owned()))),
        (None, (None, None)),
    ] {
        cx.update(|_, cx| view.update(cx, |view, cx| view.set_color(wanted, cx)));
        assert_eq!(colours(&view, cx), both);
    }
    assert_eq!(log.borrow().len(), 3, "three changes, three words");

    cx.update(|_, cx| view.update(cx, |view, cx| view.set_color(Some("blue".to_owned()), cx)));
    paint(&view, cx);
    assert_eq!(colours(&view, cx), (None, None), "blue is no colour the document holds");
    assert_eq!(log.borrow().len(), 3, "and changes nothing");
}

#[gpui::test]
fn following_a_link_brings_its_far_card_to_the_middle_and_keeps_the_zoom(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    let one = doc.add_text_node(rect_at(0.0, 0.0), "one");
    let far = doc.add_text_node(rect_at(600.0, 0.0), "far");
    let third = doc.add_text_node(rect_at(0.0, 200.0), "third");
    across(&mut doc, &one, &far);
    upright(&mut doc, &one, &third);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    click(&view, cx, at(camera(), Vec2::new(350.0, 50.0)));
    assert_eq!(links_of(&view, cx).len(), 1);
    let log = events(&view, cx);
    cx.update(|_, cx| view.update(cx, |view, cx| view.follow_link(cx)));
    paint(&view, cx);

    let shown = camera_of(&view, cx);
    assert!(close(shown.center, Vec2::new(650.0, 50.0)), "the far card is in the middle, got {:?}", shown.center);
    assert!((shown.zoom - camera().zoom).abs() < 1e-3, "the zoom stays");
    assert!(log.borrow().is_empty(), "the document did not change");

    // Nothing selected, or two links, moves nothing.
    let before = camera_of(&view, cx);
    click(&view, cx, at(camera(), Vec2::new(300.0, 300.0)));
    cx.update(|_, cx| view.update(cx, |view, cx| view.follow_link(cx)));
    paint(&view, cx);
    assert!(same_camera(camera_of(&view, cx), before), "no link selected, the view stays");

    place(&view, cx, camera());
    let before = camera_of(&view, cx);
    click(&view, cx, at(camera(), Vec2::new(350.0, 50.0)));
    shift_click(&view, cx, at(camera(), Vec2::new(50.0, 150.0)));
    assert_eq!(links_of(&view, cx).len(), 2, "two links are selected");
    cx.update(|_, cx| view.update(cx, |view, cx| view.follow_link(cx)));
    paint(&view, cx);
    assert!(same_camera(camera_of(&view, cx), before), "two links, the view stays");
}

/// A press at `from`, a move to `to` and a release there, with `shift` held.
fn shift_drag(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::shift());
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::shift());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::shift());
    paint(view, cx);
}

/// A board that allows everything.
fn plain() -> BoardSettings {
    BoardSettings { snap_to_grid: false, snap_to_objects: false, read_only: false }
}

fn set(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext, settings: BoardSettings) {
    view.update(cx, |view, cx| view.set_settings(settings, cx));
}

#[gpui::test]
fn a_box_from_the_empty_board_lets_the_links_go_unless_shift_is_held(cx: &mut TestAppContext) {
    let (doc, cards, links) = chain();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    shift_click(&view, cx, at(camera(), Vec2::new(150.0, 50.0)));
    assert_eq!(selected(&view, cx), vec![cards[0].clone()]);
    assert_eq!(links_of(&view, cx), vec![links[0].clone()]);

    // A box over the empty board touches no card and lets both go.
    drag(&view, cx, at(camera(), Vec2::new(300.0, 250.0)), at(camera(), Vec2::new(350.0, 300.0)));
    assert!(links_of(&view, cx).is_empty(), "the box lets the links go");
    assert!(selected(&view, cx).is_empty(), "and the cards");

    // With shift the cards of before stay, and a link is not a card: the box
    // adds no link to the selection, and it lets none go.
    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    shift_click(&view, cx, at(camera(), Vec2::new(150.0, 50.0)));
    assert_eq!(links_of(&view, cx).len(), 1);
    shift_drag(&view, cx, at(camera(), Vec2::new(300.0, 250.0)), at(camera(), Vec2::new(350.0, 300.0)));
    assert_eq!(selected(&view, cx), vec![cards[0].clone()], "shift keeps the card of before");
    assert_eq!(links_of(&view, cx), vec![links[0].clone()], "and the link it started with");
}

#[gpui::test]
fn a_read_only_board_takes_no_link_in_hand(cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    let link = across(&mut doc, &one, &two);
    if let Some(edge) = doc.edges.iter_mut().find(|edge| edge.id == link) {
        edge.label = Some("talks".to_owned());
        edge.color = Some("#aabbcc".to_owned());
    }
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    set(&view, cx, plain());

    // One edit first, so undo and redo have something to leave alone.
    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    cx.update(|_, cx| view.update(cx, |view, cx| view.set_color(Some("3".to_owned()), cx)));
    let before = board_of(&view, cx);
    let undoable = steps(&view, cx);
    assert_eq!(undoable, (true, false), "the colour is an undo step");

    set(&view, cx, BoardSettings { read_only: true, ..BoardSettings::default() });
    let log = events(&view, cx);

    // An end of the link, a port on the empty board, a port on a card: none of
    // them moves anything.
    drag(&view, cx, at(camera(), Vec2::new(200.0, 50.0)), at(camera(), Vec2::new(500.0, 300.0)));
    drag(&view, cx, at(camera(), Vec2::new(100.0, 50.0)), at(camera(), Vec2::new(500.0, 300.0)));
    drag(&view, cx, at(camera(), Vec2::new(100.0, 50.0)), at(camera(), Vec2::new(250.0, 50.0)));
    // A double click on the link writes no label, and `delete` takes nothing.
    double_click(&view, cx, at(camera(), Vec2::new(150.0, 50.0)));
    keys(&view, cx, "delete backspace");
    // A click still selects the link, and the calls of the contract that write
    // change nothing.
    click(&view, cx, at(camera(), Vec2::new(150.0, 50.0)));
    assert_eq!(links_of(&view, cx), vec![link.clone()], "a read-only board still selects a link");
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.edit_label(window, cx);
            view.set_link_direction(LinkDirection::Both, cx);
            view.set_color(Some("1".to_owned()), cx);
            view.remove_label(cx);
        })
    });
    paint(&view, cx);

    assert!(label_editing(&view, cx).is_none(), "no label field opens");
    assert_eq!(board_of(&view, cx), before, "the document is as it was");
    assert_eq!(steps(&view, cx), undoable, "and no step was made");
    assert!(log.borrow().is_empty(), "and nothing was reported");

    // The camera is still the view's to move.
    let seen = camera_of(&view, cx);
    cx.update(|_, cx| view.update(cx, |view, cx| view.follow_link(cx)));
    paint(&view, cx);
    assert!(!same_camera(camera_of(&view, cx), seen), "follow_link still moves the camera");
    assert_eq!(board_of(&view, cx), before, "and changes no document");
}

#[gpui::test]
fn the_handle_at_an_end_of_a_link_is_ten_view_pixels_at_every_zoom(_cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    let link = across(&mut doc, &one, &two);
    let finish = Vec2::new(200.0, 50.0);

    for zoom in [0.5, 1.0, 2.0] {
        let near = finish + Vec2::new(0.0, 4.0 / zoom);
        assert_eq!(
            interact::target(&doc, &[], None, near, zoom),
            interact::Target::LinkEnd(link.clone(), crate::links::LinkEnd::Finish),
            "four view pixels from the end is on its handle at zoom {zoom}"
        );
        let far = finish + Vec2::new(0.0, 7.0 / zoom);
        assert!(
            !matches!(interact::target(&doc, &[], None, far, zoom), interact::Target::LinkEnd(..)),
            "seven view pixels from it is not, at zoom {zoom}"
        );
    }
}

/// A camera that shows all of `example_board()` at zoom 1: view and board
/// coordinates are the same.
fn whole() -> Camera {
    Camera { center: Vec2::new(400.0, 300.0), zoom: 1.0 }
}

/// A point on the curve of the link `id`, in board units.
fn on_the_curve(doc: &CanvasDoc, id: &str) -> Vec2 {
    links::middle(doc, id).expect("the middle of a link between two cards")
}

#[gpui::test]
fn a_link_over_the_body_of_a_group_is_the_one_taken(cx: &mut TestAppContext) {
    let doc = example_board();
    let link = doc.edges.first().map(|edge| edge.id.clone()).expect("a link between two cards");
    let over = on_the_curve(&doc, &link);
    let (view, cx) = open(doc, cx);
    place(&view, cx, whole());

    // The link runs from a card to a card, both of them in the group, so the
    // press here is over the body of the group as well.
    click(&view, cx, at(whole(), over));
    assert_eq!(links_of(&view, cx), vec![link], "the link over the group");
    assert!(selected(&view, cx).is_empty(), "and not the group under it");
}

#[gpui::test]
fn a_press_on_the_body_of_a_group_away_from_its_links_takes_the_group(cx: &mut TestAppContext) {
    let (view, cx) = open(example_board(), cx);
    place(&view, cx, whole());

    click(&view, cx, at(whole(), Vec2::new(700.0, 420.0)));
    assert!(links_of(&view, cx).is_empty(), "no link runs there");
    assert_eq!(selected(&view, cx), vec!["group".to_owned()], "the body is the group");
}

#[gpui::test]
fn a_double_click_on_a_link_over_the_body_of_a_group_opens_its_label(cx: &mut TestAppContext) {
    let doc = example_board();
    let link = doc
        .edges
        .iter()
        .find(|edge| edge.label.as_deref() == Some("talks about"))
        .map(|edge| edge.id.clone())
        .expect("the labelled link of the example board");
    let over = on_the_curve(&doc, &link);
    let cards = doc.nodes.len();
    let (view, cx) = open(doc, cx);
    place(&view, cx, whole());

    double_click(&view, cx, at(whole(), over));
    assert_eq!(label_editing(&view, cx), Some((link, "talks about".to_owned())), "the field of the label of the link");
    assert_eq!(board_of(&view, cx).nodes.len(), cards, "and no card is made there");
}

#[gpui::test]
fn a_drag_that_starts_on_a_link_over_the_body_of_a_group_moves_nothing(cx: &mut TestAppContext) {
    let doc = example_board();
    let link = doc.edges.first().map(|edge| edge.id.clone()).expect("a link between two cards");
    let over = on_the_curve(&doc, &link);
    let before = doc.clone();
    let (view, cx) = open(doc, cx);
    place(&view, cx, whole());
    let log = events(&view, cx);

    drag(&view, cx, at(whole(), over), at(whole(), over + Vec2::new(60.0, 40.0)));
    assert_eq!(board_of(&view, cx), before, "a press on a link takes no card to move");
    assert_eq!(rect_of(&view, cx, "group"), Rect::from_origin_size(Vec2::new(40.0, 40.0), Vec2::new(720.0, 400.0)));
    assert_eq!(steps(&view, cx), (false, false), "and records no step");
    assert!(log.borrow().is_empty(), "and sends no event");
}
