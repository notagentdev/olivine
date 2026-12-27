//! The runs of cards the board paints between the layers over it: where a layer has to stand between the cards, so
//! that the card over it keeps the order of the document, and where it stands over the whole board.

use super::*;
use crate::ui_tests::*;

#[test]
fn the_run_before_a_layer_leaves_the_card_of_the_layer_out() {
    assert_eq!(card_runs(5, &[2]), vec![0..2, 3..5]);
    assert_eq!(card_runs(5, &[]), vec![0..5]);
    assert_eq!(card_runs(3, &[0]), vec![0..0, 1..3]);
    assert_eq!(card_runs(0, &[]), vec![0..0]);
}

#[test]
fn a_layer_cuts_the_run_only_where_a_later_card_overlaps_its_card() {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(card("one", Rect::from_origin_size(Vec2::ZERO, Vec2::new(100.0, 100.0)), "one"));
    // Over the card before it, so drawn after it.
    doc.nodes.push(card("two", Rect::from_origin_size(Vec2::new(50.0, 50.0), Vec2::new(100.0, 100.0)), "two"));
    assert_eq!(card_cuts(&doc, [0].into_iter()), vec![0]);

    let mut apart = CanvasDoc::default();
    apart.nodes.push(card("one", Rect::from_origin_size(Vec2::ZERO, Vec2::new(100.0, 100.0)), "one"));
    apart.nodes.push(card("two", Rect::from_origin_size(Vec2::new(200.0, 0.0), Vec2::new(100.0, 100.0)), "two"));
    assert!(card_cuts(&apart, [0, 1].into_iter()).is_empty());
}
